//! Score-to-segment event planning (STA/ART chains, noise schedules, timing).

use super::levels::*;
use super::phonemes::*;
use super::pitch::*;
use super::state::*;
use super::*;

pub(crate) fn find_table<'a>(bank: &'a DdiBank, key: &[String]) -> Option<&'a Vec<DdiVariant>> {
    if key.len() == 1 {
        bank.get_sta(&key[0])
    } else {
        let refs: Vec<&str> = key.iter().map(|s| s.as_str()).collect();
        bank.get_art(&refs)
    }
}

/// Build a sequence of (segment, start_block, end_block) for one note.
pub(crate) fn note_segments(
    bank: &DdiBank,
    note: &MidiNote,
    start_blk: u32,
    end_blk: u32,
    target: f32,
    prev_phoneme: Option<&str>,
    legato_in: bool,
    legato_out: bool,
) -> Vec<EventSeg> {
    let (cons, vowel) = kana_phonemes(&note.lyric);
    let len = end_blk.saturating_sub(start_blk);
    if len == 0 || (cons.is_none() && vowel.is_none()) {
        return Vec::new();
    }
    let mut out: Vec<EventSeg> = Vec::new();
    let vowel_name = vowel.unwrap_or("a");
    let cons_name = cons;

    // Leading articulation: C->V if consonant; for legato vowels use the
    // previous phoneme -> current vowel transition (e.g. ART(a,i)); otherwise
    // Sil->V.
    let link_key: Option<Vec<String>> = if cons_name.is_none() && legato_in {
        prev_phoneme.map(|p| vec![p.to_string(), vowel_name.to_string()])
    } else {
        None
    };
    let link_exists = link_key
        .as_ref()
        .map(|k| find_table(bank, k).is_some())
        .unwrap_or(false);
    let lead_key: Vec<String> = if let Some(c) = cons_name {
        vec![c.to_string(), vowel_name.to_string()]
    } else if link_exists {
        link_key.unwrap()
    } else {
        vec!["Sil".to_string(), vowel_name.to_string()]
    };
    let lead_ok = find_table(bank, &lead_key).is_some();
    // Timing: the articulation onset is played sequentially (one frame per
    // block), so the consonant gets its natural duration (longer fricatives,
    // shorter plosives), while the stationary vowel holds the rest of the note.
    let is_cv = cons_name.is_some();
    let len_us = len as usize;
    let tail_len = if legato_out {
        0
    } else if is_cv {
        ((len / 8).clamp(2, 4)) as usize
    } else {
        ((len / 10).clamp(2, 3)) as usize
    }
    .min(len_us.saturating_sub(1));
    let lead_nominal = if let Some(c) = cons_name {
        match c {
            "s" | "S" | "h" | "C" | "p\\" | "z" | "Z" | "h\\" => 9usize,
            "k" | "k'" | "t" | "t'" | "p" | "p'" | "d" | "d'" | "b" | "b'" | "g" | "g'" | "tS"
            | "ts" | "dZ" | "dz" => 6usize,
            _ => 7usize, // nasals / liquids / glides
        }
    } else if link_exists {
        ((len / 2).clamp(4, 9)) as usize
    } else {
        ((len / 4).clamp(3, 8)) as usize
    };
    let lead_len = lead_nominal.min(len_us.saturating_sub(tail_len + 1)).max(1);
    let main_len = (len_us.saturating_sub(lead_len + tail_len).max(1)) as u32;
    let mode_lead = if is_cv {
        SegMode::LeadCv
    } else {
        SegMode::LeadVowel
    };
    let mut cur = start_blk;
    if lead_ok && lead_len > 0 {
        out.push(EventSeg {
            midi: note.midi,
            note_sb: 0,
            velocity: note.velocity,
            seg: SegSpec {
                key: lead_key,
                mode: mode_lead,
            },
            target,
            start_blk: cur,
            end_blk: cur + lead_len as u32,
            gain: 1.0,
            note_eb: end_blk,
            vowel_split_len: 0,
            split_len: 0,
            lead_scale: 1.0,
            tail_scale: 1.0,
            special_lead: false,
            special_tail: false,
            args: [-1, -1, -1, -1],
            var_pitch: f32::NAN,
            clip_start: 0,
            sta_off: 0,
        });
        cur += lead_len as u32;
    }
    // Stationary phoneme: vowel if present else consonant/N.
    let sta_key: Vec<String> = vec![vowel_name.to_string()];
    if find_table(bank, &sta_key).is_some() && main_len > 0 {
        let seg_len = (cur + main_len).min(end_blk).saturating_sub(cur).max(1);
        out.push(EventSeg {
            midi: note.midi,
            note_sb: 0,
            velocity: note.velocity,
            seg: SegSpec {
                key: sta_key,
                mode: SegMode::Sta,
            },
            target,
            start_blk: cur,
            end_blk: cur + seg_len,
            gain: 1.0,
            note_eb: end_blk,
            vowel_split_len: 0,
            split_len: 0,
            lead_scale: 1.0,
            tail_scale: 1.0,
            special_lead: false,
            special_tail: false,
            args: [-1, -1, -1, -1],
            var_pitch: f32::NAN,
            clip_start: 0,
            sta_off: 0,
        });
        cur += seg_len;
    }
    // Trailing articulation V->Sil (tail uses end portion of ART).
    if cur < end_blk {
        let tail_key = vec![vowel_name.to_string(), "Sil".to_string()];
        if find_table(bank, &tail_key).is_some() {
            out.push(EventSeg {
                midi: note.midi,
                note_sb: 0,
                velocity: note.velocity,
                seg: SegSpec {
                    key: tail_key,
                    mode: SegMode::Tail,
                },
                target,
                start_blk: cur,
                end_blk: end_blk,
                gain: 1.0,
                note_eb: end_blk,
                vowel_split_len: 0,
                split_len: 0,
                lead_scale: 1.0,
                tail_scale: 1.0,
                special_lead: false,
                special_tail: false,
                args: [-1, -1, -1, -1],
                var_pitch: f32::NAN,
                clip_start: 0,
                sta_off: 0,
            });
        }
    }
    out
}

pub(crate) fn emit_seg(
    bank: &DdiBank,
    out: &mut Vec<EventSeg>,
    key: Vec<String>,
    mode: SegMode,
    start: u32,
    end: u32,
    note: &PlanNote,
    split_len: i32,
    lead_scale: f32,
    tail_scale: f32,
    special_lead: bool,
    special_tail: bool,
    args: [i32; 4],
    var_pitch: f32,
    sta_off: u32,
) {
    if end <= start || find_table(bank, &key).is_none() {
        return;
    }
    let mut vowel_split_len = 0u16;
    if matches!(mode, SegMode::LeadCv)
        && key.len() == 1 + 1
        && is_note_vowel(bank, &key[0])
        && is_note_vowel(bank, &key[1])
    {
        let dt = note.sb as i64 - start as i64;
        if dt > 0 {
            vowel_split_len = dt.min(65535) as u16;
        }
    }
    out.push(EventSeg {
        midi: note.midi,
        velocity: note.velocity,
        note_sb: note.sb,
        seg: SegSpec { key, mode },
        target: note.target,
        start_blk: start,
        end_blk: end,
        gain: note.gain,
        note_eb: note.eb,
        vowel_split_len,
        split_len: split_len.max(0).min(u16::MAX as i32) as u16,
        lead_scale,
        tail_scale,
        special_lead,
        special_tail,
        args,
        var_pitch,
        clip_start: 0,
        sta_off,
    });
}

pub(crate) fn make_key(a: &str, b: &str) -> Vec<String> {
    vec![a.to_string(), b.to_string()]
}

fn nuc_of(rows: &[String], bank: &DdiBank) -> usize {
    rows.iter()
        .position(|r| bank.in_group(r, "Vowels"))
        .unwrap_or(rows.len() - 1)
}

pub(crate) const MIN_STA: u32 = 20;

pub(crate) const GAP_BRIDGE: u32 = 20;

pub(crate) static NOISE_BYTES: &[u8] = include_bytes!("../../assets/noise_table.bin");

pub(crate) fn noise_tab(i: usize) -> f32 {
    let o = (i & 1023) * 4;
    f32::from_le_bytes([
        NOISE_BYTES[o],
        NOISE_BYTES[o + 1],
        NOISE_BYTES[o + 2],
        NOISE_BYTES[o + 3],
    ])
}

/// Deterministic noise state backed by a fixed table, advancing one entry
/// per sample because the phase argument is an integer.
pub(crate) struct StaNoise {
    pub(crate) idx: u32,
}

impl StaNoise {
    fn new() -> Self {
        StaNoise { idx: 0 }
    }
    fn eval(&mut self, a: f32, b: f32) -> f32 {
        let v = noise_tab(self.idx as usize);
        self.idx = (self.idx + 1) & 1023;
        a + b * v
    }
    /// Returns the pair of random modulation factors
    /// `(0.25 + 0.20*t, 0.15 + 0.10*t)`, derived from the constants
    /// 0.05/0.45 and 0.75/0.95 in f32.
    fn pair(&mut self) -> (f32, f32) {
        let a_lo: f32 = 0.05;
        let a_hi: f32 = 0.45;
        let mid1 = (a_hi + a_lo) * 0.5;
        let span1 = a_hi - mid1;
        let b_lo: f32 = 0.75;
        let b_hi: f32 = 0.95;
        let mid2 = (b_hi + b_lo) * 0.5;
        let span2 = b_hi - mid2;
        let fall_start = 1.0f32 - mid2;
        let f1 = self.eval(mid1, span1);
        let f2 = self.eval(fall_start, span2);
        (f1, f2)
    }
}

/// Rounds to the nearest integer using floor(x + 0.5).
pub(crate) fn noise_round(x: f32) -> i64 {
    ((x as f64) + 0.5).floor() as i64
}

/// Splits a stationary segment into chunks using the deterministic noise
/// table and the call count (advanced two entries per chunk).
pub(crate) fn sta_chunks(len: u32, cnt: u32, noise: &mut StaNoise) -> Vec<(u32, u32)> {
    if len == 0 {
        return Vec::new();
    }
    let cnt = cnt.max(1) as i64;
    let limit = (len as i64).min(20);
    let mut rem = len as i64;
    let mut out = Vec::new();
    let mut chunk_idx = 0i64;
    while rem > 0 {
        let (f1, f2) = noise.pair();
        let cf = cnt as f32;
        let r1 = noise_round(f1 * cf);
        let r2 = noise_round(f2 * cf);
        let later_chunk = chunk_idx > 0;
        let (mut window_end, mut window_start): (i64, i64);
        if rem > cnt {
            if !later_chunk {
                let excess = rem - cnt;
                if excess >= limit {
                    window_end = cnt;
                    window_start = 0;
                } else {
                    window_end = noise_round((rem as f32) * 0.5f32);
                    window_start = 0;
                }
            } else {
                window_end = cnt - r2;
                window_start = r1;
                let cap = limit;
                let span = window_end - window_start;
                if !(span > cap || cnt < cap) {
                    let mut adjusted_span = window_start - window_end + cap;
                    let rh = noise_round((adjusted_span as f32) * 0.5f32);
                    let probe = window_start - rh;
                    let start_adjust = if probe > 0 {
                        let rh2 = noise_round((adjusted_span as f32) * 0.5f32);
                        window_start - rh2
                    } else {
                        0
                    };
                    let excess = window_start - start_adjust;
                    adjusted_span -= excess;
                    window_start -= excess;
                    window_end += adjusted_span;
                    window_end = window_end.min(cnt);
                }
                let mut adjusted_span = window_start - window_end + rem;
                if adjusted_span < limit {
                    let rh = noise_round((adjusted_span as f32) * 0.5f32);
                    let probe = window_start - rh;
                    let start_adjust = if probe > 0 {
                        let rh2 = noise_round((adjusted_span as f32) * 0.5f32);
                        window_start - rh2
                    } else {
                        0
                    };
                    let excess = window_start - start_adjust;
                    adjusted_span -= excess;
                    window_start -= excess;
                    window_end += adjusted_span;
                    window_end = window_end.min(cnt);
                }
            }
        } else if !later_chunk {
            window_end = rem;
            window_start = 0;
        } else {
            // On a later chunk with remaining <= cnt, the window offset is
            // `min(r1, cnt - rem)` and the window end is `rem + offset`.
            window_start = r1.min(cnt - rem);
            window_end = window_start + rem;
        }
        let chunk = (window_end - window_start).clamp(1, rem) as u32;
        out.push((chunk, window_start.max(0) as u32));
        rem -= chunk as i64;
        chunk_idx += 1;
    }
    out
}

fn variant_candidates(
    bank: &DdiBank,
    key: &[String],
    pmin: f32,
    pmax: f32,
) -> Vec<([i32; 8], f32)> {
    let Some(tab) = find_table(bank, key) else {
        return vec![([0; 8], 0.0)];
    };
    if tab.is_empty() {
        return vec![([0; 8], 0.0)];
    }
    let lo_p = pmin.min(pmax);
    let hi_p = pmin.max(pmax);
    let i1 = nearest_variant_idx(tab, lo_p);
    let i2 = nearest_variant_idx(tab, hi_p);
    let (lo, hi) = if i1 <= i2 { (i1, i2) } else { (i2, i1) };
    let mut out: Vec<([i32; 8], f32)> = Vec::new();
    for v in tab.iter().take(hi + 1).skip(lo) {
        if !out
            .iter()
            .any(|(fa, p)| *fa == v.frame_align && (*p - v.pitch).abs() < 1e-4)
        {
            out.push((v.frame_align, v.pitch));
        }
    }
    if out.is_empty() {
        let v = &tab[lo];
        out.push((v.frame_align, v.pitch));
    }
    out
}

fn pitch_error_cost(avg: f32, vp: f32, len: i64) -> f64 {
    if vp <= -1.0e30 {
        10000.0
    } else if avg < vp {
        (vp - avg) as f64 * len as f64
    } else {
        ((avg - vp) * 0.85) as f64 * len as f64
    }
}

fn range_pitch_cost(pc: &[f32], start: i64, end: i64, vp: f32) -> f64 {
    let a = start.max(0) as usize;
    let b = end.max(0) as usize;
    if b <= a || a >= pc.len() {
        return 10000.0;
    }
    let b = b.min(pc.len());
    let len = (b - a) as i64;
    let mut sum = 0.0f64;
    let mut cnt = 0i64;
    for x in &pc[a..b] {
        if x.is_finite() {
            sum += *x as f64;
            cnt += 1;
        }
    }
    if cnt == 0 {
        return 10000.0;
    }
    let avg = (sum / cnt as f64) as f32;
    pitch_error_cost(avg, vp, len)
}

pub(crate) struct NoteGeom {
    pub(crate) incoming: Vec<(usize, Vec<String>)>,
    pub(crate) tail: Vec<(usize, Vec<String>)>,
    #[allow(dead_code)]
    pub(crate) phrase_start: bool,
    /// Stationary phoneme for the STEADY segment (nucleus for multi-phoneme rows).
    pub(crate) steady_ph: Option<String>,
    /// Frame alignment and pitch of the incoming records (parallel to
    /// `incoming` when lengths match; used by short-gap reallocation).
    pub(crate) inc_fas: Vec<[i32; 8]>,
    pub(crate) inc_pitches: Vec<f32>,
}

/// Stationary segment metadata: provisional and final lengths, frame count,
/// and start block.
#[derive(Clone, Copy, Default)]
pub(crate) struct StaMeta {
    pub(crate) prov_len: i64,
    pub(crate) final_len: i64,
    pub(crate) cnt: u32,
    pub(crate) sta_start: u32,
}

fn plan_pitch_blocks(notes: &[PlanNote]) -> Vec<(u32, u32, u8, DseStyle)> {
    notes
        .iter()
        .map(|n| (n.sb, n.eb, n.midi, n.style))
        .collect()
}

pub(crate) fn build_native_events(bank: &DdiBank, notes: &[PlanNote]) -> Vec<EventSeg> {
    let sched = compute_noise_schedule(bank, notes);
    build_native_events_inner(bank, notes, Some(&sched)).0
}

/// Computes the noise schedule for a single session without chunk splitting:
/// all selected notes are exported sequentially in one score.
pub(crate) fn compute_noise_schedule_flat(bank: &DdiBank, notes: &[PlanNote]) -> Vec<u32> {
    let mut sched = vec![0u32; notes.len()];
    let n = notes.len();
    if n == 0 {
        return sched;
    }
    let mut reset = vec![false; n];
    let mut prev_eb = 0u32;
    for (j, note) in notes.iter().enumerate() {
        reset[j] = j == 0 || note.force_reset || note.sb > prev_eb.saturating_add(GAP_BRIDGE);
        prev_eb = note.eb;
    }
    let mut metas: Vec<Vec<StaMeta>> = Vec::with_capacity(n);
    for j in 0..n {
        let (_, m) = build_native_events_inner(bank, &notes[..=j], None);
        metas.push(m);
    }
    let mut noise = StaNoise::new();
    let sel_cnt = |note: &PlanNote, sta_start: u32, len: i64, pc: &[f32], fallback: u32| -> u32 {
        if len <= 0 || fallback == 0 {
            return fallback;
        }
        let last = sta_start as i64 + len - 1;
        if last < 0 || (last as usize) >= pc.len() {
            return fallback;
        }
        let pitch = pc[last as usize];
        if !pitch.is_finite() {
            return fallback;
        }
        let key = [note.rows.last().cloned().unwrap_or_else(|| "a".to_string())];
        if let Some(tab) = find_table(bank, &key) {
            if let Some(v) = pick_nearest(tab, pitch) {
                if !v.offsets.is_empty() {
                    return v.offsets.len() as u32;
                }
            }
        }
        fallback
    };
    for j in 0..n {
        let pn_pref = plan_pitch_blocks(&notes[..=j]);
        let max_blk = notes[..=j].iter().map(|nn| nn.eb).max().unwrap_or(0) as usize + 128;
        let pc = build_native_pitch_curve_blocks_styled(&pn_pref, max_blk);
        if j > 0 && !reset[j] {
            let m = metas[j][j - 1];
            if m.final_len >= MIN_STA as i64 && m.cnt > 0 {
                sched[j - 1] = noise.idx;
                let cnt = sel_cnt(&notes[j - 1], m.sta_start, m.final_len, &pc, m.cnt);
                let _ = sta_chunks(m.final_len as u32, cnt, &mut noise);
            }
        }
        let m = metas[j][j];
        let is_last = j + 1 == n || reset[j + 1];
        if m.prov_len >= MIN_STA as i64 && m.cnt > 0 {
            if is_last {
                sched[j] = noise.idx;
            }
            let cnt = sel_cnt(&notes[j], m.sta_start, m.prov_len, &pc, m.cnt);
            let _ = sta_chunks(m.prov_len as u32, cnt, &mut noise);
        } else if is_last && m.final_len >= MIN_STA as i64 && m.cnt > 0 {
            sched[j] = noise.idx;
            let cnt = sel_cnt(&notes[j], m.sta_start, m.final_len, &pc, m.cnt);
            let _ = sta_chunks(m.final_len as u32, cnt, &mut noise);
        }
    }
    sched
}

pub(crate) fn build_native_events_flat(bank: &DdiBank, notes: &[PlanNote]) -> Vec<EventSeg> {
    let sched = compute_noise_schedule_flat(bank, notes);
    build_native_events_inner(bank, notes, Some(&sched)).0
}

/// Plans independent 2048-block sessions with a 512-block pre-roll. Each
/// session is planned separately and events owned by notes in the main
/// `[C, C+2048)` range are kept.
pub(crate) fn build_native_events_chunked(bank: &DdiBank, notes: &[PlanNote]) -> Vec<EventSeg> {
    if notes.is_empty() {
        return Vec::new();
    }
    let max_eb = notes.iter().map(|n| n.eb).max().unwrap_or(0) as usize;
    let mut out: Vec<EventSeg> = Vec::new();
    let mut chunk_start = 0usize;
    while chunk_start < max_eb {
        let end = chunk_start + 2048;
        let base = chunk_start.saturating_sub(512);
        let sel: Vec<PlanNote> = notes
            .iter()
            .filter(|n| {
                let sb = n.sb as usize;
                sb >= base && sb < end
            })
            .cloned()
            .collect();
        if !sel.is_empty() {
            let evs = build_native_events(bank, &sel);
            for mut ev in evs {
                let lo = chunk_start as u32;
                let hi = end as u32;
                if ev.end_blk > lo && ev.start_blk < hi {
                    ev.clip_start = lo;
                    out.push(ev);
                }
            }
        }
        chunk_start = end;
    }
    out
}

/// Exports notes sequentially per chunk: each note gets a provisional
/// chunking pass when added and, unless last in its phrase, a final pass when
/// the next note is added. Both consume the shared noise table.
pub(crate) fn compute_noise_schedule(bank: &DdiBank, notes: &[PlanNote]) -> Vec<u32> {
    let mut sched = vec![0u32; notes.len()];
    if notes.is_empty() {
        return sched;
    }
    // Main chunk groups (notes whose starts belong to [C, C+2048)).
    let mut i0 = 0usize;
    while i0 < notes.len() {
        let cid = notes[i0].sb / 2048;
        let mut i1 = i0 + 1;
        while i1 < notes.len() && notes[i1].sb / 2048 == cid {
            i1 += 1;
        }
        // The chunk score includes 512 blocks of earlier notes: base = C - 512,
        // selecting base <= start < end.
        let base = (cid * 2048).saturating_sub(512);
        let mut s0 = i0;
        while s0 > 0 && notes[s0 - 1].sb >= base {
            s0 -= 1;
        }
        let main_off = i0 - s0;
        let chunk = &notes[s0..i1];
        let n = chunk.len();
        let mut reset = vec![false; n];
        let mut prev_eb = 0u32;
        for (j, note) in chunk.iter().enumerate() {
            reset[j] = j == 0 || note.force_reset || note.sb > prev_eb.saturating_add(GAP_BRIDGE);
            prev_eb = note.eb;
        }
        // Prefix planning mirrors sequential export: at export j the phrase
        // ends at note j (provisional stationary segment), and adding note j
        // finalizes the previous note's stationary segment.
        let mut metas: Vec<Vec<StaMeta>> = Vec::with_capacity(n);
        for j in 0..n {
            let (_, m) = build_native_events_inner(bank, &chunk[..=j], None);
            metas.push(m);
        }
        let mut noise = StaNoise::new();
        let sel_cnt =
            |note: &PlanNote, sta_start: u32, len: i64, pc: &[f32], fallback: u32| -> u32 {
                if len <= 0 || fallback == 0 {
                    return fallback;
                }
                let last = sta_start as i64 + len - 1;
                if last < 0 || (last as usize) >= pc.len() {
                    return fallback;
                }
                let pitch = pc[last as usize];
                if !pitch.is_finite() {
                    return fallback;
                }
                let key = [note.rows.last().cloned().unwrap_or_else(|| "a".to_string())];
                if let Some(tab) = find_table(bank, &key) {
                    if let Some(v) = pick_nearest(tab, pitch) {
                        if !v.offsets.is_empty() {
                            return v.offsets.len() as u32;
                        }
                    }
                }
                fallback
            };
        for j in 0..n {
            // Prefix pitch curve after adding note j (sequential export).
            let pn_pref = plan_pitch_blocks(&chunk[..=j]);
            let max_blk = chunk[..=j].iter().map(|nn| nn.eb).max().unwrap_or(0) as usize + 128;
            let mut pc_pref: Option<Vec<f32>> = None;
            let mut get_pc = || -> Vec<f32> {
                if pc_pref.is_none() {
                    pc_pref = Some(build_native_pitch_curve_blocks_styled(&pn_pref, max_blk));
                }
                pc_pref.as_ref().unwrap().clone()
            };
            if j > 0 && !reset[j] {
                let m = metas[j][j - 1];
                if m.final_len >= MIN_STA as i64 && m.cnt > 0 {
                    if j - 1 >= main_off {
                        sched[s0 + j - 1] = noise.idx;
                    }
                    let pc = get_pc();
                    let cnt = sel_cnt(&chunk[j - 1], m.sta_start, m.final_len, &pc, m.cnt);
                    let _ = sta_chunks(m.final_len as u32, cnt, &mut noise);
                }
            }
            let m = metas[j][j];
            let is_last = j + 1 == n || reset[j + 1];
            if m.prov_len >= MIN_STA as i64 && m.cnt > 0 {
                if is_last && j >= main_off {
                    sched[s0 + j] = noise.idx;
                }
                let pc = get_pc();
                let cnt = sel_cnt(&chunk[j], m.sta_start, m.prov_len, &pc, m.cnt);
                let _ = sta_chunks(m.prov_len as u32, cnt, &mut noise);
            } else if is_last && m.final_len >= MIN_STA as i64 && m.cnt > 0 {
                if j >= main_off {
                    sched[s0 + j] = noise.idx;
                }
                let pc = get_pc();
                let cnt = sel_cnt(&chunk[j], m.sta_start, m.final_len, &pc, m.cnt);
                let _ = sta_chunks(m.final_len as u32, cnt, &mut noise);
            }
        }
        i0 = i1;
    }
    sched
}

/// Determines which notes use the short-gap path, where the pitch pass runs
/// twice for the same note. Checks the onset state against the free gap using
/// the same row-chain selection as the reset multi-phoneme planner.
/// Clipping at block 0 clamps the phoneme timeline to t >= 0 and
/// redistributes a shared phoneme's remaining duration between the two
/// adjacent records proportionally to the original slot widths (ties round
/// down).
pub(crate) fn short_gap_triggers(bank: &DdiBank, notes: &[PlanNote]) -> Vec<bool> {
    let mut out = vec![false; notes.len()];
    let mut prev_eb = 0u32;
    let mut prev_valid = false;
    for (k, note) in notes.iter().enumerate() {
        let gap = note.sb as i64 - prev_eb as i64;
        let rows = &note.rows;
        if prev_valid && gap > 20 && !rows.is_empty() {
            let nuc = rows
                .iter()
                .position(|r| bank.in_group(r, "Vowels"))
                .unwrap_or(rows.len() - 1);
            let mut onset_keys: Vec<Vec<String>> = Vec::new();
            for i in 0..=nuc {
                let key = if i == 0 {
                    make_key("Sil", &rows[0])
                } else {
                    make_key(&rows[i - 1], &rows[i])
                };
                if find_table(bank, &key).is_some() {
                    onset_keys.push(key);
                } else if i > 0 {
                    let sub = make_key("Sil", &rows[i]);
                    if find_table(bank, &sub).is_some() {
                        onset_keys.push(sub);
                    }
                }
            }
            if onset_keys.is_empty() {
                onset_keys.push(make_key("Sil", &rows[nuc]));
            }
            let pn_cur = plan_pitch_blocks(&notes[..=k]);
            let max_blk = notes[..=k].iter().map(|n| n.eb).max().unwrap_or(0) as usize + 128;
            let pc = build_native_pitch_curve_blocks_styled(&pn_cur, max_blk);
            let range_start = ((note.sb as i64 - 68).max(0)).max(prev_eb as i64) as usize;
            let range_end = note.eb as usize;
            let mut pmin = f32::INFINITY;
            let mut pmax = f32::NEG_INFINITY;
            for bb in range_start..range_end.min(pc.len()) {
                let v = pc[bb];
                if v.is_finite() {
                    if v < pmin {
                        pmin = v;
                    }
                    if v > pmax {
                        pmax = v;
                    }
                }
            }
            if !pmin.is_finite() {
                pmin = note.target;
                pmax = note.target;
            }
            let center = note.target - 75.0;
            let mut fas: Vec<[i32; 8]> = Vec::with_capacity(onset_keys.len());
            for key in &onset_keys {
                let fa = selected_fa_range(bank, key, pmin, pmax, center)
                    .or_else(|| selected_fa(bank, key, center))
                    .unwrap_or([0; 8]);
                fas.push(fa);
            }
            let n_on = onset_keys.len();
            let (_, tot, _) = state_triples(
                bank,
                &fas,
                &onset_keys[0][0],
                1.0,
                Some(1),
                velocity_arg4(note.velocity),
            );
            let interior_tot: i64 = (1..2 * n_on - 1)
                .map(|i| i32::from(*tot.get(i).unwrap_or(&0)) as i64)
                .sum();
            let gap_sec = gap as f64 * BLOCK_SEC;
            let count = nuc + 1;
            let bvar28 = gap_sec >= 0.4 || (gap_sec >= 0.3 && count <= 3);
            if !bvar28 && gap < interior_tot {
                out[k] = true;
            }
        }
        prev_eb = note.eb;
        prev_valid = !note.rows.is_empty() && note.eb > note.sb;
    }
    out
}

pub(crate) fn pitch_double_flags(bank: &DdiBank, notes: &[PlanNote]) -> Vec<bool> {
    short_gap_triggers(bank, notes)
}

pub(crate) fn clip_chain_at_zero(inc: &mut [(Vec<String>, PairInfo, f32)], sb: i64) {
    let n = inc.len();
    if n == 0 {
        return;
    }
    let mut before_last = 0i64;
    for k in 0..n - 1 {
        before_last += inc[k].1.lead_len as i64 + inc[k].1.tail_len as i64;
    }
    let start0 = sb - inc[n - 1].1.lead_len as i64 - before_last;
    if start0 >= 0 {
        return;
    }
    let mut t = vec![0i64; n + 1];
    t[0] = start0;
    for k in 0..n {
        t[k + 1] = t[k] + inc[k].1.lead_len as i64 + inc[k].1.tail_len as i64;
    }
    let mut na4 = vec![0i64; n];
    let mut na5 = vec![0i64; n];
    // First phoneme: only record 0's incoming (lead) slot.
    let e0 = t[0] + inc[0].1.lead_len as i64;
    na4[0] = (e0.max(0) - t[0].max(0)).max(0);
    // Middle phonemes: record j-1's outgoing slot plus record j's incoming slot.
    for j in 1..n {
        let b = inc[j - 1].1.tail_len as i64;
        let a = inc[j].1.lead_len as i64;
        let s = t[j - 1] + inc[j - 1].1.lead_len as i64;
        let e = s + b + a;
        if e <= 0 || b + a <= 0 {
            na5[j - 1] = 0;
            na4[j] = 0;
        } else if s >= 0 {
            na5[j - 1] = b;
            na4[j] = a;
        } else {
            let dur = e;
            let den = b + a;
            let num = dur * b;
            let mut q = num / den;
            let r = num % den;
            if 2 * r > den {
                q += 1;
            }
            na5[j - 1] = q;
            na4[j] = dur - q;
        }
    }
    na5[n - 1] = inc[n - 1].1.tail_len as i64;
    for k in 0..n {
        inc[k].1.lead_len = na4[k] as i32;
        inc[k].1.tail_len = na5[k] as i32;
    }
}

/// Converts note velocity to the lead scaling factor: `velocity / 128`,
/// with 127 clamped to 1.0.
fn velocity_arg4(v: u8) -> f32 {
    if v >= 127 { 1.0 } else { f32::from(v) / 128.0 }
}

fn prefix_curves(notes: &[PlanNote], k: usize) -> (Vec<f32>, Vec<f32>) {
    let pn_cur = plan_pitch_blocks(&notes[..=k]);
    let max_blk = notes[..=k].iter().map(|n| n.eb).max().unwrap_or(0) as usize + 128;
    let pc_cur = build_native_pitch_curve_blocks_styled(&pn_cur, max_blk);
    let lc_cur = build_native_level_curve(&notes[..=k], max_blk);
    (pc_cur, lc_cur)
}

fn record_flags(bank: &DdiBank, recs: &[NRec]) -> Vec<bool> {
    let mut flags = vec![false; 2 * recs.len()];
    for (i, r) in recs.iter().enumerate() {
        let s = r.key.get(0).map(|s| s.as_str()).unwrap_or("");
        let d = r.key.get(1).map(|s| s.as_str()).unwrap_or("");
        flags[2 * i] = stretch_flag0(bank, s);
        flags[2 * i + 1] = stretch_flag0(bank, d);
    }
    flags
}

#[derive(Default)]
struct PlannerState {
    final_pairs: Vec<Option<PairInfo>>,
    final_pitches: Vec<Option<f32>>,
    geoms: Vec<NoteGeom>,
    prev_c: Option<StateSim>,
    prev_sb: u32,
    prev_eb: u32,
    prev_target: f32,
    prev_last_ph: String,
    prev_is_n: bool,
    phrase_start_notes: Vec<bool>,
    prev_stable_blk: u32,
}

struct NotePrev {
    prev_c: Option<StateSim>,
    prev_sb: u32,
    prev_eb: u32,
    prev_target: f32,
    prev_last_ph: String,
    prev_is_n: bool,
    prev_stable_blk: u32,
}

fn plan_reset_multi(
    bank: &DdiBank,
    notes: &[PlanNote],
    k: usize,
    note: &PlanNote,
    rows: &Vec<String>,
    target: f32,
    onset_center: f32,
    opening: f32,
    pc_cur: &[f32],
    lc_cur: &[f32],
    pmin_cur: f32,
    pmax_cur: f32,
    range_start: usize,
    sel: &impl Fn(&[String], f32, Option<f32>) -> Option<[i32; 8]>,
    final_pairs: &mut Vec<Option<PairInfo>>,
    final_pitches: &mut Vec<Option<f32>>,
    geoms: &mut Vec<NoteGeom>,
    phrase_start_notes: &mut Vec<bool>,
    mut prev_c: Option<StateSim>,
    mut prev_sb: u32,
    mut prev_eb: u32,
    mut prev_target: f32,
    mut prev_last_ph: String,
    mut prev_is_n: bool,
    mut prev_stable_blk: u32,
) -> NotePrev {
    let _ = (
        &prev_c,
        prev_sb,
        prev_eb,
        prev_target,
        &prev_last_ph,
        prev_is_n,
    );

    // Multi-phoneme note at a phrase reset (clusters, codas, diphthongs).
    // Builds two states:
    //  * onset = Sil->r0 ... ->nucleus (first vowel row),
    //  * tail state = [last onset transition] + tail transitions
    //    (nucleus->coda ... ->Sil).
    // Length pairs come from state triples on both states and interior length
    // allocation on the tail state.
    let nuc = rows
        .iter()
        .position(|r| bank.in_group(r, "Vowels"))
        .unwrap_or(rows.len() - 1);
    let mut onset_keys: Vec<Vec<String>> = Vec::new();
    for i in 0..=nuc {
        let key = if i == 0 {
            make_key("Sil", &rows[0])
        } else {
            make_key(&rows[i - 1], &rows[i])
        };
        if find_table(bank, &key).is_some() {
            onset_keys.push(key);
        } else if i > 0 {
            let sub = make_key("Sil", &rows[i]);
            if find_table(bank, &sub).is_some() {
                onset_keys.push(sub);
            }
        }
    }
    let mut tail_keys: Vec<Vec<String>> = Vec::new();
    if nuc + 1 < rows.len() {
        for i in (nuc + 1)..rows.len() {
            tail_keys.push(make_key(&rows[i - 1], &rows[i]));
        }
        tail_keys.push(make_key(rows.last().unwrap(), "Sil"));
    } else {
        tail_keys.push(make_key(&rows[nuc], "Sil"));
    }
    // Only transitions present in the voicebank articulation table enter the
    // state chain (e.g. English has no Sil->t transition).
    onset_keys.retain(|k| find_table(bank, k).is_some());
    if onset_keys.is_empty() {
        onset_keys.push(make_key("Sil", &rows[nuc]));
    }
    tail_keys.retain(|k| find_table(bank, k).is_some());
    let all_keys: Vec<Vec<String>> = onset_keys.iter().chain(tail_keys.iter()).cloned().collect();
    let mut all_fas: Vec<[i32; 8]> = Vec::with_capacity(all_keys.len());
    let mut all_pitches: Vec<f32> = Vec::with_capacity(all_keys.len());
    let n_on_keys = onset_keys.len();
    for (ki, key) in all_keys.iter().enumerate() {
        // Tail transitions (including the final ->Sil) follow the
        // current note's target; onset transitions use the reset
        // onset centre.
        let is_tail = ki >= n_on_keys;
        let center = if is_tail { target } else { onset_center };
        let fa = sel(key, center, None).unwrap_or([0; 8]);
        let p = variant_pitch_by_fa_near(bank, key, fa, center)
            .or_else(|| variant_pitch_by_fa(bank, key, fa))
            .unwrap_or(0.0);
        all_fas.push(fa);
        all_pitches.push(p);
    }
    let rm_score = crate::config::var("V4_RM_SCORE")
        .map(|v| v != "0")
        .unwrap_or(true);
    if rm_score && !all_keys.is_empty() {
        let cands: Vec<Vec<([i32; 8], f32)>> = all_keys
            .iter()
            .map(|k| variant_candidates(bank, k, pmin_cur, pmax_cur))
            .collect();
        let mut n_c: usize = 1;
        for c in &cands {
            n_c = n_c.saturating_mul(c.len());
        }
        if n_c > 0 && n_c <= 1024 {
            let sb_i = note.sb as i64;
            let eb_i = note.eb as i64;
            let rm_anchor = crate::config::var("V4_RM_ANCHOR")
                .map(|v| v != "0")
                .unwrap_or(true);
            let rm_lo68 = crate::config::var("V4_RM_LO68")
                .map(|v| v == "1")
                .unwrap_or(false);
            let pre_start = if rm_lo68 {
                (sb_i - 68).max(0)
            } else {
                range_start as i64
            };
            let span_pre = (sb_i - pre_start).max(1) as i32;
            let dur_sc = note.eb.saturating_sub(note.sb).max(1) as i32;
            let first_on = onset_keys[0][0].clone();
            let m_sc = 1 + tail_keys.len();
            let eval_rm = |picks: &[usize]| -> Option<f64> {
                let mut on_recs: Vec<NRec> = Vec::with_capacity(n_on_keys);
                let mut on_pitches: Vec<f32> = Vec::with_capacity(n_on_keys);
                for i in 0..n_on_keys {
                    let (fa, p) = cands[i][picks[i]];
                    on_pitches.push(p);
                    on_recs.push(NRec {
                        tid: 0,
                        key: onset_keys[i].clone(),
                        fa,
                        pitch: p,
                    });
                }
                let on_fas: Vec<[i32; 8]> = on_recs.iter().map(|r| r.fa).collect();
                let (r_pre, t_pre, d_pre) = state_triples(bank, &on_fas, &first_on, 1.0, None, 0.5);
                let fl_pre = flags_for_recs(bank, &on_recs);
                let (f_pre, o1_pre, o0_pre) = allocate_interior_lengths_out_range_ex(
                    &r_pre,
                    &t_pre,
                    &d_pre,
                    &fl_pre,
                    span_pre,
                    0,
                    2 * n_on_keys - 1,
                    true,
                    false,
                );
                let adj_pre_rm = adjacency_penalty(&on_recs, 0, 2 * n_on_keys - 1, Some(2), None);
                let f0_pre = trial_reset_state_score(
                    &f_pre,
                    &on_pitches,
                    0,
                    2 * n_on_keys - 1,
                    pre_start,
                    sb_i,
                    &pc_cur,
                    &lc_cur,
                    adj_pre_rm,
                    rm_anchor,
                    o0_pre,
                    2,
                ) as f64;
                let mut s2_recs: Vec<NRec> = Vec::with_capacity(m_sc);
                let mut s2_pitches: Vec<f32> = Vec::with_capacity(m_sc);
                for r in 0..m_sc {
                    let ci = (n_on_keys - 1) + r;
                    let (fa, p) = cands[ci][picks[ci]];
                    let key = if r == 0 {
                        onset_keys[n_on_keys - 1].clone()
                    } else {
                        tail_keys[r - 1].clone()
                    };
                    s2_pitches.push(p);
                    s2_recs.push(NRec {
                        tid: 0,
                        key,
                        fa,
                        pitch: p,
                    });
                }
                let s2_fas: Vec<[i32; 8]> = s2_recs.iter().map(|r| r.fa).collect();
                let s2_first = s2_recs[0].key[0].clone();
                let (r2, t2, d2) = state_triples(bank, &s2_fas, &s2_first, 1.0, None, 0.5);
                let fl2 = flags_for_recs(bank, &s2_recs);
                let (f_n, o1_n, o0_n) = allocate_interior_lengths_out_range_ex(
                    &r2,
                    &t2,
                    &d2,
                    &fl2,
                    dur_sc,
                    1,
                    2 * m_sc - 1,
                    false,
                    true,
                );
                let adj_note_rm = adjacency_penalty(&s2_recs, 1, 2 * m_sc - 1, Some(2), None);
                let f0_note = trial_reset_state_score(
                    &f_n,
                    &s2_pitches,
                    1,
                    2 * m_sc - 1,
                    sb_i,
                    eb_i,
                    &pc_cur,
                    &lc_cur,
                    adj_note_rm,
                    false,
                    o0_n,
                    2,
                ) as f64;
                let sum_pre: f64 = (0..2 * n_on_keys - 1)
                    .map(|j| f_pre.get(j).copied().unwrap_or(0).max(0) as f64)
                    .sum();
                let sum_note: f64 = (1..2 * m_sc - 1)
                    .map(|j| f_n.get(j).copied().unwrap_or(0).max(0) as f64)
                    .sum();
                let w0 = sum_pre + sum_note;
                let f0 = if w0 > 0.0 {
                    (f0_pre * sum_pre + f0_note * sum_note) / w0
                } else {
                    0.0
                };
                let f1 = if span_pre + dur_sc > 0 {
                    (o1_pre as f64 * span_pre as f64 + o1_n as f64 * dur_sc as f64)
                        / (span_pre + dur_sc) as f64
                } else {
                    0.0
                };
                Some(f0 + f1)
            };
            let total_v = all_keys.len();
            let mut picks = vec![0usize; total_v];
            let mut best_cost = f64::INFINITY;
            let mut best_picks = picks.clone();
            let mut first = true;
            while first || {
                let mut inc = true;
                for ci in (0..total_v).rev() {
                    picks[ci] += 1;
                    if picks[ci] < cands[ci].len() {
                        inc = false;
                        break;
                    }
                    picks[ci] = 0;
                }
                if inc { false } else { true }
            } {
                first = false;
                if let Some(sc) = eval_rm(&picks) {
                    if sc + 1e-6 < best_cost {
                        best_cost = sc;
                        best_picks = picks.clone();
                    }
                }
            }
            for ci in 0..total_v {
                let (fa, p) = cands[ci][best_picks[ci]];
                all_fas[ci] = fa;
                all_pitches[ci] = p;
            }
        }
    }
    let n_on = onset_keys.len();
    let (raw_on, tot_on, _dif_on) = state_triples(
        bank,
        &all_fas[..n_on],
        &onset_keys[0][0],
        1.0,
        Some(1),
        velocity_arg4(note.velocity),
    );
    let mut s2_keys: Vec<Vec<String>> = Vec::new();
    s2_keys.push(onset_keys[n_on - 1].clone());
    s2_keys.extend(tail_keys.iter().cloned());
    let mut s2_fas: Vec<[i32; 8]> = Vec::new();
    s2_fas.push(all_fas[n_on - 1]);
    s2_fas.extend(all_fas[n_on..].iter().cloned());
    let m = s2_keys.len();
    let (raw2, tot2, dif2) = state_triples(bank, &s2_fas, &s2_keys[0][0], opening, None, 0.5);
    let mut tids: Vec<usize> = Vec::with_capacity(all_keys.len());
    for _ in 0..all_keys.len() {
        let tid = final_pairs.len();
        final_pairs.push(None);
        final_pitches.push(None);
        tids.push(tid);
    }
    for (i, tid) in tids.iter().enumerate() {
        final_pitches[*tid] = Some(all_pitches[i]);
    }
    let mut s2_recs: Vec<NRec> = Vec::with_capacity(m);
    for r in 0..m {
        let ki = (n_on - 1) + r;
        s2_recs.push(NRec {
            tid: tids[ki],
            key: s2_keys[r].clone(),
            fa: s2_fas[r],
            pitch: all_pitches[ki],
        });
    }
    let flags2 = record_flags(bank, &s2_recs);
    let dur_note = note.eb.saturating_sub(note.sb).max(1) as i32;
    let (mut f2, _o1, _o0) = allocate_interior_lengths_out_range_ex(
        &raw2,
        &tot2,
        &dif2,
        &flags2,
        dur_note,
        1,
        2 * m - 1,
        false,
        true,
    );
    rebalance_boundary_lengths(bank, &mut f2, &s2_recs);
    if f2.len() < 2 * m {
        f2.resize(2 * m, -1);
    }
    f2[0] = tot_on[2 * (n_on - 1)];
    f2[2 * m - 1] = tot2[2 * m - 1];
    let mut on_recs: Vec<NRec> = Vec::with_capacity(n_on);
    for ki in 0..n_on {
        on_recs.push(NRec {
            tid: tids[ki],
            key: onset_keys[ki].clone(),
            fa: all_fas[ki],
            pitch: all_pitches[ki],
        });
    }
    // onset transitions
    for ki in 0..n_on {
        let (lead_len, tail_len) = if ki + 1 < n_on {
            (tot_on[2 * ki], tot_on[2 * ki + 1])
        } else {
            (tot_on[2 * ki], f2[1])
        };
        let (f8v, f9v, argsv) = if ki + 1 == n_on {
            let (a, b) = state_factor_pair_opening(bank, &s2_recs[0].key[0], 0, opening);
            (a, b, calc_boundary_flags(&s2_recs, &f2, 0))
        } else if ki == 0 {
            (1.0, 1.0, calc_boundary_flags(&on_recs, &raw_on, 0))
        } else {
            let (a, b) = state_factor_pair(bank, &on_recs[0].key[0], ki, false);
            (a, b, calc_boundary_flags(&on_recs, &raw_on, ki))
        };
        let tid = tids[ki];
        final_pairs[tid] = Some(pair_info(lead_len, tail_len, f8v, f9v, argsv));
    }
    // tail transitions (state2 records 1..m-1)
    for r in 1..m {
        let (lead_len, tail_len) = if r + 1 < m {
            (f2[2 * r], f2[2 * r + 1])
        } else {
            (f2[2 * r], tot2[2 * m - 1])
        };
        let (f8v, f9v) = state_factor_pair_opening(bank, &s2_recs[0].key[0], r, opening);
        let argsv = calc_boundary_flags(&s2_recs, &f2, r);
        let tid = tids[n_on + (r - 1)];
        final_pairs[tid] = Some(pair_info(lead_len, tail_len, f8v, f9v, argsv));
    }
    let has_cont = k + 1 < notes.len()
        && !notes[k + 1].rows.is_empty()
        && notes[k + 1].sb <= note.eb.saturating_add(GAP_BRIDGE);
    let mut geom_incoming: Vec<(usize, Vec<String>)> = Vec::new();
    for ki in 0..n_on {
        geom_incoming.push((tids[ki], onset_keys[ki].clone()));
    }
    let mut geom_tail: Vec<(usize, Vec<String>)> = Vec::new();
    let _ = has_cont;
    for ti in 0..tail_keys.len() {
        geom_tail.push((tids[n_on + ti], tail_keys[ti].clone()));
    }
    let steady_ph = if find_table(bank, &[rows[nuc].clone()]).is_some() {
        Some(rows[nuc].clone())
    } else {
        None
    };
    // prev_stable_blk mirrors the transition into the last row.
    let sel_key_idx = if nuc + 1 < rows.len() {
        n_on + tail_keys.len() - 2
    } else {
        n_on - 1
    };
    let sel_tid = tids[sel_key_idx];
    if let Some(pi) = final_pairs.get(sel_tid).and_then(|v| *v) {
        let fa_diff = (all_fas[sel_key_idx][7] - all_fas[sel_key_idx][6]).max(0);
        let stable_off = pi.tail_len.min(fa_diff);
        prev_stable_blk = (note.sb as i64 + stable_off as i64).max(0) as u32;
    }
    prev_c = Some(StateSim {
        recs: s2_recs,
        f: f2,
        lead_len_0: tot_on[2 * (n_on - 1)],
    });
    prev_sb = note.sb;
    prev_eb = note.eb;
    prev_target = target;
    prev_last_ph = rows[rows.len() - 1].clone();
    prev_is_n = rows.last().map(|v| v == "N").unwrap_or(false);
    phrase_start_notes.push(true);
    geoms.push(NoteGeom {
        incoming: geom_incoming,
        tail: geom_tail,
        phrase_start: true,
        steady_ph,
        inc_fas: all_fas[..n_on].to_vec(),
        inc_pitches: all_pitches[..n_on].to_vec(),
    });
    NotePrev {
        prev_c,
        prev_sb,
        prev_eb,
        prev_target,
        prev_last_ph,
        prev_is_n,
        prev_stable_blk,
    }
}

#[allow(clippy::too_many_arguments)]
fn plan_continuation_multi(
    bank: &DdiBank,
    note: &PlanNote,
    rows: &Vec<String>,
    target: f32,
    opening: f32,
    pc_cur: &[f32],
    lc_cur: &[f32],
    pmin_cur: f32,
    pmax_cur: f32,
    sel: &impl Fn(&[String], f32, Option<f32>) -> Option<[i32; 8]>,
    final_pairs: &mut Vec<Option<PairInfo>>,
    final_pitches: &mut Vec<Option<f32>>,
    geoms: &mut Vec<NoteGeom>,
    phrase_start_notes: &mut Vec<bool>,
    mut prev_c: Option<StateSim>,
    mut prev_sb: u32,
    mut prev_eb: u32,
    mut prev_target: f32,
    mut prev_last_ph: String,
    mut prev_is_n: bool,
    mut prev_stable_blk: u32,
) -> NotePrev {
    let _ = (prev_eb, prev_is_n);

    // Continuation of a multi-phoneme note (legato clusters/codas).
    // Main state = previous state records without the last tail record, plus
    // the bridge (previous last phoneme -> rows[0]) and onset transitions
    // through the first vowel. Tail state is [last onset] + coda->Sil.
    let prev_state = match prev_c.as_ref() {
        Some(p) => p,
        None => {
            // Should not happen; fall back to reset special path.
            phrase_start_notes.push(false);
            geoms.push(NoteGeom {
                incoming: Vec::new(),
                tail: Vec::new(),
                phrase_start: false,
                steady_ph: None,
                inc_fas: Vec::new(),
                inc_pitches: Vec::new(),
            });
            return NotePrev {
                prev_c: None,
                prev_sb: note.sb,
                prev_eb: note.eb,
                prev_target: target,
                prev_last_ph: rows[rows.len() - 1].clone(),
                prev_is_n: rows.last().map(|v| v == "N").unwrap_or(false),
                prev_stable_blk,
            };
        }
    };
    let mut prev_kept: Vec<NRec> = if prev_state.recs.is_empty() {
        Vec::new()
    } else {
        prev_state.recs[..prev_state.recs.len() - 1].to_vec()
    };
    // Tail records kept from the previous state are re-selected by
    // the joint state scoring below (record 0 keeps its variant).
    let nuc = rows
        .iter()
        .position(|r| bank.in_group(r, "Vowels"))
        .unwrap_or(rows.len() - 1);
    let mut onset_keys: Vec<Vec<String>> = Vec::new();
    let bridge = make_key(&prev_last_ph, &rows[0]);
    let first_is_bridge = find_table(bank, &bridge).is_some();
    if first_is_bridge {
        onset_keys.push(bridge);
    } else if find_table(bank, &make_key("Sil", &rows[0])).is_some() {
        onset_keys.push(make_key("Sil", &rows[0]));
    }
    for i in 0..nuc {
        let k = make_key(&rows[i], &rows[i + 1]);
        if find_table(bank, &k).is_some() {
            onset_keys.push(k);
        } else {
            let close = make_key(&rows[i], "Sil");
            if find_table(bank, &close).is_some() {
                onset_keys.push(close);
            }
            let restart = make_key("Sil", &rows[i + 1]);
            if find_table(bank, &restart).is_some() {
                onset_keys.push(restart);
            }
        }
    }
    let mut tail_keys: Vec<Vec<String>> = Vec::new();
    if nuc + 1 < rows.len() {
        for i in (nuc + 1)..rows.len() {
            tail_keys.push(make_key(&rows[i - 1], &rows[i]));
        }
        tail_keys.push(make_key(rows.last().unwrap(), "Sil"));
    } else {
        tail_keys.push(make_key(&rows[nuc], "Sil"));
    }
    tail_keys.retain(|k| find_table(bank, k).is_some());
    let n_new = onset_keys.len();
    let dur_note_early = note.eb.saturating_sub(note.sb).max(1) as i32;
    let budget_main_early = (note.sb as i32 - prev_sb as i32).max(1);
    let all_keys: Vec<Vec<String>> = onset_keys.iter().chain(tail_keys.iter()).cloned().collect();
    let eps = 1e-6f64;
    let mut heuristic_fas: Vec<[i32; 8]> = Vec::with_capacity(all_keys.len());
    let mut heuristic_pitches: Vec<f32> = Vec::with_capacity(all_keys.len());
    for (ki, key) in all_keys.iter().enumerate() {
        let center = if ki == 0 && first_is_bridge {
            if target < prev_target - 250.0 {
                target + 75.0
            } else {
                prev_target
            }
        } else if target - prev_target > 250.0 {
            target - 75.0
        } else if prev_target - target > 250.0 {
            target + 75.0
        } else {
            prev_target
        };
        let fa = sel(key, center, None).unwrap_or([0; 8]);
        let p = variant_pitch_by_fa_near(bank, key, fa, center)
            .or_else(|| variant_pitch_by_fa(bank, key, fa))
            .unwrap_or(0.0);
        heuristic_fas.push(fa);
        heuristic_pitches.push(p);
    }
    let mut new_fas: Vec<[i32; 8]> = heuristic_fas[..n_new].to_vec();
    let mut new_pitches: Vec<f32> = heuristic_pitches[..n_new].to_vec();
    let prev_var_indices: Vec<usize> = (1..prev_kept.len()).collect();
    let n_prev_vars = prev_var_indices.len();
    let cand_lists: Vec<Vec<([i32; 8], f32)>> =
        if prev_kept.is_empty() || all_keys.is_empty() || pmin_cur > pmax_cur {
            Vec::new()
        } else {
            let mut cl: Vec<Vec<([i32; 8], f32)>> = Vec::new();
            for &ri in &prev_var_indices {
                cl.push(variant_candidates(
                    bank,
                    &prev_kept[ri].key,
                    pmin_cur,
                    pmax_cur,
                ));
            }
            cl.extend(
                all_keys
                    .iter()
                    .map(|k| variant_candidates(bank, k, pmin_cur, pmax_cur)),
            );
            cl
        };
    let mut n_combos: usize = 1;
    if !cand_lists.is_empty() {
        for c in &cand_lists {
            n_combos = n_combos.saturating_mul(c.len());
        }
    }
    if !cand_lists.is_empty() && n_combos > 0 && n_combos <= 1024 && !prev_kept.is_empty() {
        let prev_len_eval = prev_kept.len();
        let total_keys = all_keys.len();
        let total_vars = n_prev_vars + total_keys;
        let sb_eval = note.sb as i64;
        let eb_eval = note.eb as i64;
        let vel4 = velocity_arg4(note.velocity);
        let main_first_eval = prev_kept[0].key[0].clone();
        let eval_combo = |picks: &[usize]| -> Option<f64> {
            let mut trial_prev = prev_kept.clone();
            for (pvi, &ri) in prev_var_indices.iter().enumerate() {
                let (fa, p) = cand_lists[pvi][picks[pvi]];
                trial_prev[ri].fa = fa;
                trial_prev[ri].pitch = p;
            }
            let mut fas_all: Vec<[i32; 8]> = Vec::with_capacity(total_keys);
            let mut pit_all: Vec<f32> = Vec::with_capacity(total_keys);
            for ci in 0..total_keys {
                let (fa, p) = cand_lists[n_prev_vars + ci][picks[n_prev_vars + ci]];
                fas_all.push(fa);
                pit_all.push(p);
            }
            let mut main_recs = trial_prev.clone();
            for i in 0..n_new {
                main_recs.push(NRec {
                    tid: 0,
                    key: onset_keys[i].clone(),
                    fa: fas_all[i],
                    pitch: pit_all[i],
                });
            }
            let main_fas: Vec<[i32; 8]> = main_recs.iter().map(|r| r.fa).collect();
            let (raw_main, tot_main, dif_main) =
                state_triples(bank, &main_fas, &main_first_eval, opening, Some(3), vel4);
            let flags_main = record_flags(bank, &main_recs);
            let (mut f_main, out1_main, _m0) = allocate_interior_lengths_out_range_ex(
                &raw_main,
                &tot_main,
                &dif_main,
                &flags_main,
                budget_main_early,
                1,
                2 * main_recs.len() - 1,
                false,
                true,
            );
            rebalance_boundary_lengths(bank, &mut f_main, &main_recs);

            let m = 1 + tail_keys.len();
            let mut s2_recs: Vec<NRec> = Vec::with_capacity(m);
            s2_recs.push(NRec {
                tid: 0,
                key: onset_keys[n_new - 1].clone(),
                fa: fas_all[n_new - 1],
                pitch: pit_all[n_new - 1],
            });
            for ti in 0..tail_keys.len() {
                let ci = n_new + ti;
                s2_recs.push(NRec {
                    tid: 0,
                    key: tail_keys[ti].clone(),
                    fa: fas_all[ci],
                    pitch: pit_all[ci],
                });
            }
            let s2_fas: Vec<[i32; 8]> = s2_recs.iter().map(|r| r.fa).collect();
            let s2_first = s2_recs[0].key[0].clone();
            let (raw2, tot2, dif2) = state_triples(bank, &s2_fas, &s2_first, opening, None, 0.5);
            let flags2 = record_flags(bank, &s2_recs);
            let (mut f2, out1_tail, out0_tail) = allocate_interior_lengths_out_range_ex(
                &raw2,
                &tot2,
                &dif2,
                &flags2,
                dur_note_early,
                1,
                2 * m - 1,
                false,
                true,
            );
            rebalance_boundary_lengths(bank, &mut f2, &s2_recs);
            if f2.len() < 2 * m {
                f2.resize(2 * m, -1);
            }
            let last_main_idx = prev_len_eval + n_new - 1;
            if 2 * last_main_idx + 1 >= raw_main.len() {
                return None;
            }
            f2[0] = raw_main[2 * last_main_idx];
            f2[2 * m - 1] = tot2[2 * m - 1];

            let mut onset_pairs: Vec<(i64, i64, f32)> = Vec::with_capacity(n_new);
            for j in 0..n_new {
                let idx = prev_len_eval + j;
                let lead_len = f_main
                    .get(2 * idx)
                    .copied()
                    .filter(|v| *v >= 0)
                    .unwrap_or_else(|| raw_main.get(2 * idx).copied().unwrap_or(0))
                    as i64;
                let tail_len = if j + 1 < n_new {
                    f_main
                        .get(2 * idx + 1)
                        .copied()
                        .filter(|v| *v >= 0)
                        .unwrap_or_else(|| raw_main.get(2 * idx + 1).copied().unwrap_or(0))
                        as i64
                } else {
                    f2.get(1).copied().unwrap_or(0).max(0) as i64
                };
                onset_pairs.push((lead_len, tail_len, pit_all[j]));
            }
            let tail_mode: u32 = crate::config::parse("V4_TAIL_MODE").unwrap_or(0);
            let main_mode: u32 = crate::config::parse("V4_MAIN_MODE").unwrap_or(0);
            let trial_mode: u32 = crate::config::parse("V4_TRIAL_MODE").unwrap_or(0);
            let n_main = main_recs.len();
            let tenv = |k: &str, d: u32| -> u32 { crate::config::parse(k).unwrap_or(d) };
            let t_arg = tenv("V4_T_ARG", 0);
            let t_adj = tenv("V4_T_ADJ", 0) == 1;
            let t_st = tenv("V4_T_ST", 2) as usize;
            let t_bud = tenv("V4_T_BUD", 0);
            let t_inh = tenv("V4_T_INH", 0);
            let tt_arg = tenv("V4_TT_ARG", 0);
            let tt_adj = tenv("V4_TT_ADJ", 0) == 1;
            let tt_start = tenv("V4_TT_ST", 1) as usize;
            let tt_fill = tenv("V4_TT_FILL", 0);
            let (sf_main, sf_tail, out1_main_s, out1_tail_s): (Vec<i32>, Vec<i32>, f32, f32) =
                if trial_mode == 1 {
                    let (traw_m, ttot_m, tdif_m) = match t_arg {
                        1 => {
                            state_triples(bank, &main_fas, &main_first_eval, opening, Some(3), vel4)
                        }
                        2 => state_triples(bank, &main_fas, &main_first_eval, opening, None, 0.5),
                        3 => state_triples(bank, &main_fas, &main_first_eval, 1.0, Some(3), vel4),
                        _ => state_triples(bank, &main_fas, &main_first_eval, 1.0, None, 0.5),
                    };
                    let tflags_m = record_flags(bank, &main_recs);
                    let st_idx = if t_st == 1 {
                        1
                    } else if 2 * n_main - 1 > 2 {
                        2
                    } else {
                        2 * prev_len_eval
                    };
                    let trial_budget_main = if t_bud == 1 {
                        (note.sb as i32 - prev_sb as i32).max(0)
                    } else {
                        (note.sb as i64 - prev_stable_blk as i64).max(0) as i32
                    };
                    let (mut tf_m, o1_m) = allocate_interior_lengths_out_range(
                        &traw_m,
                        &ttot_m,
                        &tdif_m,
                        &tflags_m,
                        trial_budget_main,
                        st_idx,
                        2 * n_main - 1,
                    );
                    if t_adj {
                        rebalance_boundary_lengths(bank, &mut tf_m, &main_recs);
                    }
                    if let Some(pstate) = prev_c.as_ref() {
                        if t_inh == 0 {
                            for kk in 0..st_idx.min(tf_m.len()) {
                                if kk < pstate.f.len() {
                                    tf_m[kk] = pstate.f[kk];
                                }
                            }
                            tf_m[0] = pstate.lead_len_0;
                        } else if t_inh == 2 {
                            for kk in 0..st_idx.min(tf_m.len()) {
                                if kk < pstate.f.len() {
                                    tf_m[kk] = pstate.f[kk];
                                }
                            }
                        }
                    }
                    let (traw_t, ttot_t, tdif_t) = match tt_arg {
                        1 => state_triples(bank, &s2_fas, &s2_recs[0].key[0], opening, None, 0.5),
                        2 => state_triples(bank, &s2_fas, &s2_recs[0].key[0], 1.0, None, 0.5),
                        _ => state_triples(bank, &s2_fas, &s2_recs[0].key[0], 1.0, None, 0.5),
                    };
                    let tflags_t = record_flags(bank, &s2_recs);
                    let (mut tf_t, o1_t) = allocate_interior_lengths_out_range(
                        &traw_t,
                        &ttot_t,
                        &tdif_t,
                        &tflags_t,
                        dur_note_early,
                        tt_start,
                        2 * m - 1,
                    );
                    if tt_adj {
                        rebalance_boundary_lengths(bank, &mut tf_t, &s2_recs);
                    }
                    if tf_t.len() < 2 * m {
                        tf_t.resize(2 * m, -1);
                    }
                    if tt_fill == 0 {
                        let c_a4_0 = tf_m.get(2 * (n_main - 1)).copied().unwrap_or(0);
                        tf_t[0] = c_a4_0;
                    }
                    tf_t[2 * m - 1] = traw_t[2 * m - 1];
                    (tf_m, tf_t, o1_m, o1_t)
                } else {
                    let _ = (main_fas, s2_fas);
                    (
                        f_main.clone(),
                        f2.clone(),
                        out1_main as f32,
                        out1_tail as f32,
                    )
                };
            let range_start_pre = if 2 * n_main > 3 {
                2
            } else {
                (2 * n_main).saturating_sub(2)
            };
            let range_end_pre = 2 * n_main - 1;
            let nom_a = (sb_eval - prev_stable_blk as i64).max(0);
            let nom_b = (eb_eval - sb_eval).max(0);
            let main_pitches: Vec<f32> = main_recs.iter().map(|r| r.pitch).collect();
            let block_start_pre = (sb_eval - nom_a).max(0);
            let cadj: u32 = crate::config::parse("V4_C_ADJ").unwrap_or(0);
            let adj_pre = if cadj == 1 {
                0.0
            } else {
                adjacency_penalty(&main_recs, range_start_pre, range_end_pre, None, Some(2))
            };
            let mut sum_a = 0i64;
            let f0_pre = if main_mode == 1 {
                // Geometric onset-chain cost.
                let mut onset_raw = 0.0f64;
                let mut next_start = sb_eval;
                for j in (0..n_new).rev() {
                    let (lead_len, tail_len, vp) = onset_pairs[j];
                    let (st, en) = if j + 1 == n_new {
                        (sb_eval - lead_len, sb_eval + tail_len)
                    } else {
                        (next_start - (lead_len + tail_len), next_start)
                    };
                    onset_raw += range_pitch_cost(&pc_cur, st, en, vp);
                    sum_a += (en - st).max(1);
                    next_start = st;
                }
                let span = sum_a.max(1) as f64;
                0.0025 * onset_raw / span
            } else {
                for j in range_start_pre..range_end_pre.min(sf_main.len()) {
                    sum_a += sf_main[j].max(0) as i64;
                }
                if main_mode == 2 {
                    trial_state_score(
                        &sf_main,
                        &main_pitches,
                        range_start_pre,
                        range_end_pre,
                        prev_sb as i64,
                        sb_eval,
                        &pc_cur,
                        &lc_cur,
                        adj_pre,
                    ) as f64
                } else {
                    trial_state_score(
                        &sf_main,
                        &main_pitches,
                        range_start_pre,
                        range_end_pre,
                        block_start_pre,
                        sb_eval,
                        &pc_cur,
                        &lc_cur,
                        adj_pre,
                    ) as f64
                }
            };
            let tail_arg7 = if tail_mode == 3 { 2 } else { 1 };
            let tail_sum_b: i64 = (tail_arg7..2 * m - 1)
                .map(|j| sf_tail.get(j).copied().unwrap_or(0).max(0) as i64)
                .sum();
            let s2_pitches: Vec<f32> = s2_recs.iter().map(|r| r.pitch).collect();
            let adj_tail = if cadj == 1 {
                0.0
            } else if tail_mode == 5 {
                adjacency_penalty(&s2_recs, 2, 2 * m - 1, Some(n_main), None)
            } else {
                adjacency_penalty(&s2_recs, 1, 2 * m - 1, Some(n_main), None)
            };
            let f0_tail = match tail_mode {
                1 => trial_reset_state_score(
                    &sf_tail,
                    &s2_pitches,
                    1,
                    2 * m - 1,
                    sb_eval,
                    eb_eval,
                    &pc_cur,
                    &lc_cur,
                    adj_tail,
                    true,
                    out0_tail,
                    2,
                ) as f64,
                2 => trial_state_score(
                    &sf_tail,
                    &s2_pitches,
                    1,
                    2 * m - 1,
                    sb_eval,
                    eb_eval,
                    &pc_cur,
                    &lc_cur,
                    adj_tail,
                ) as f64,
                3 => trial_state_score(
                    &sf_tail,
                    &s2_pitches,
                    2,
                    2 * m - 1,
                    sb_eval,
                    eb_eval,
                    &pc_cur,
                    &lc_cur,
                    adj_tail,
                ) as f64,
                4 => trial_state_score(
                    &sf_tail,
                    &s2_pitches,
                    1,
                    2 * m - 1,
                    sb_eval,
                    eb_eval,
                    &pc_cur,
                    &lc_cur,
                    0.0,
                ) as f64,
                5 => trial_state_score(
                    &sf_tail,
                    &s2_pitches,
                    1,
                    2 * m - 1,
                    sb_eval,
                    eb_eval,
                    &pc_cur,
                    &lc_cur,
                    adj_tail,
                ) as f64,
                _ => trial_reset_state_score(
                    &sf_tail,
                    &s2_pitches,
                    1,
                    2 * m - 1,
                    sb_eval,
                    eb_eval,
                    &pc_cur,
                    &lc_cur,
                    adj_tail,
                    false,
                    out0_tail,
                    2,
                ) as f64,
            };
            let ccomb: u32 = crate::config::parse("V4_C_COMB").unwrap_or(0);
            let cf1m: u32 = crate::config::parse("V4_C_F1").unwrap_or(0);
            let sum_a_f = sum_a.max(0) as f64;
            let sum_b_f = tail_sum_b.max(0) as f64;
            let f0 = match ccomb {
                1 => f0_pre + f0_tail,
                2 => {
                    if nom_a + nom_b > 0 {
                        (f0_pre * nom_a as f64 + f0_tail * nom_b as f64) / (nom_a + nom_b) as f64
                    } else {
                        0.0
                    }
                }
                3 => {
                    if nom_a + nom_b > 0 {
                        (f0_pre * nom_a.max(1) as f64 + f0_tail * nom_b.max(1) as f64)
                            / (nom_a.max(1) + nom_b.max(1)) as f64
                    } else {
                        0.0
                    }
                }
                4 => f0_pre * sum_a_f + f0_tail * sum_b_f,
                5 => {
                    if nom_a + nom_b > 0 {
                        (f0_pre + f0_tail) * (nom_a + nom_b) as f64 / 2.0
                    } else {
                        0.0
                    }
                }
                _ => {
                    if sum_a_f + sum_b_f > 0.0 {
                        (f0_pre * sum_a_f + f0_tail * sum_b_f) / (sum_a_f + sum_b_f)
                    } else {
                        0.0
                    }
                }
            };
            let f1v = if cf1m == 1 {
                0.0
            } else if nom_a + nom_b > 0 {
                (out1_main_s as f64 * nom_a as f64 + out1_tail_s as f64 * nom_b as f64)
                    / (nom_a + nom_b) as f64
            } else {
                0.0
            };
            Some(f0 + f1v)
        };
        let mut picks = vec![0usize; total_vars];
        let mut best_cost = f64::INFINITY;
        let mut best_picks: Vec<usize> = picks.clone();
        let mut first = true;
        while first || {
            let mut inc = true;
            for ci in (0..total_vars).rev() {
                picks[ci] += 1;
                if picks[ci] < cand_lists[ci].len() {
                    inc = false;
                    break;
                }
                picks[ci] = 0;
            }
            if inc { false } else { true }
        } {
            first = false;
            if let Some(c) = eval_combo(&picks) {
                if c + eps < best_cost {
                    best_cost = c;
                    best_picks = picks.clone();
                }
            }
        }
        for (pvi, &ri) in prev_var_indices.iter().enumerate() {
            let (fa, p) = cand_lists[pvi][best_picks[pvi]];
            prev_kept[ri].fa = fa;
            prev_kept[ri].pitch = p;
        }
        for r in prev_kept.iter() {
            if let Some(slot) = final_pitches.get_mut(r.tid) {
                *slot = Some(r.pitch);
            }
        }
        for ci in 0..total_keys {
            let (fa, p) = cand_lists[n_prev_vars + ci][best_picks[n_prev_vars + ci]];
            if ci < n_new {
                new_fas[ci] = fa;
                new_pitches[ci] = p;
            } else {
                if ci == n_new { /* placeholder */ }
                let _ = (fa, p);
            }
        }
        // Keep tail fas/pitches in parallel vectors for the later code.
        let mut tail_fas_opt: Vec<[i32; 8]> = Vec::with_capacity(tail_keys.len());
        let mut tail_pitches_opt: Vec<f32> = Vec::with_capacity(tail_keys.len());
        for ci in n_new..total_keys {
            let (fa, p) = cand_lists[n_prev_vars + ci][best_picks[n_prev_vars + ci]];
            tail_fas_opt.push(fa);
            tail_pitches_opt.push(p);
        }
        // Stash tail selections in local env via extending new_fas/new_pitches
        // after onset entries (the code below splits them again).
        new_fas.extend(tail_fas_opt);
        new_pitches.extend(tail_pitches_opt);
    } else {
        new_fas.extend_from_slice(&heuristic_fas[n_new..]);
        new_pitches.extend_from_slice(&heuristic_pitches[n_new..]);
    }
    // Allocate tids for new onset + tail keys.
    let mut new_tids: Vec<usize> = Vec::new();
    for _ in 0..(n_new + tail_keys.len()) {
        let tid = final_pairs.len();
        final_pairs.push(None);
        final_pitches.push(None);
        new_tids.push(tid);
    }
    for (i, tid) in new_tids.iter().enumerate() {
        final_pitches[*tid] = Some(new_pitches[i]);
    }
    let mut new_onset_recs: Vec<NRec> = Vec::with_capacity(n_new);
    for i in 0..n_new {
        new_onset_recs.push(NRec {
            tid: new_tids[i],
            key: onset_keys[i].clone(),
            fa: new_fas[i],
            pitch: new_pitches[i],
        });
    }
    let mut main_recs: Vec<NRec> = prev_kept.clone();
    let prev_len = main_recs.len();
    main_recs.extend(new_onset_recs.iter().cloned());
    let main_fas: Vec<[i32; 8]> = main_recs.iter().map(|r| r.fa).collect();
    let main_first = main_recs[0].key[0].clone();
    let (raw_main, tot_main, dif_main) = state_triples(
        bank,
        &main_fas,
        &main_first,
        opening,
        Some(3),
        velocity_arg4(note.velocity),
    );
    let flags_main = record_flags(bank, &main_recs);
    let dur_note = note.eb.saturating_sub(note.sb).max(1) as i32;
    // The continuation main-state budget spans from the start of the previous
    // note to the start of this note.
    let budget_main = (note.sb as i32 - prev_sb as i32).max(1);
    let (mut f_main, _m1, _m0) = allocate_interior_lengths_out_range_ex(
        &raw_main,
        &tot_main,
        &dif_main,
        &flags_main,
        budget_main,
        1,
        2 * main_recs.len() - 1,
        false,
        true,
    );
    rebalance_boundary_lengths(bank, &mut f_main, &main_recs);
    // Update pairs of the records kept from the previous state (they are
    // rewritten when the next note is attached).
    for i in 0..prev_len {
        let tid = prev_kept[i].tid;
        let old = final_pairs.get(tid).and_then(|v| *v);
        let lead_len = if i == 0 {
            old.map(|p| p.lead_len).unwrap_or(raw_main[2 * i])
        } else if f_main.get(2 * i).copied().unwrap_or(-1) >= 0 {
            f_main[2 * i]
        } else {
            raw_main[2 * i]
        };
        let tail_len = if f_main.get(2 * i + 1).copied().unwrap_or(-1) >= 0 {
            f_main[2 * i + 1]
        } else {
            old.map(|p| p.tail_len).unwrap_or(raw_main[2 * i + 1])
        };
        let (f8v, f9v) = state_factor_pair_opening(bank, &main_first, i, opening);
        let argsv = calc_boundary_flags(&main_recs, &f_main, i);
        final_pairs[tid] = Some(pair_info(lead_len, tail_len, f8v, f9v, argsv));
    }
    let mut s2_keys: Vec<Vec<String>> = Vec::new();
    if let Some(last_on) = onset_keys.last() {
        s2_keys.push(last_on.clone());
    }
    s2_keys.extend(tail_keys.iter().cloned());
    if s2_keys.is_empty() {
        phrase_start_notes.push(false);
        geoms.push(NoteGeom {
            incoming: Vec::new(),
            tail: Vec::new(),
            phrase_start: false,
            steady_ph: None,
            inc_fas: Vec::new(),
            inc_pitches: Vec::new(),
        });
        return NotePrev {
            prev_c,
            prev_sb: note.sb,
            prev_eb: note.eb,
            prev_target: target,
            prev_last_ph: rows[rows.len() - 1].clone(),
            prev_is_n: rows.last().map(|v| v == "N").unwrap_or(false),
            prev_stable_blk,
        };
    }
    let m = s2_keys.len();
    let mut s2_recs: Vec<NRec> = Vec::with_capacity(m);
    // Tail state record 0 is the last onset key: tid = new_tids[n_new - 1].
    let last_on_tid = new_tids[n_new - 1];
    let last_on_fa = new_fas[n_new - 1];
    let last_on_pitch = new_pitches[n_new - 1];
    s2_recs.push(NRec {
        tid: last_on_tid,
        key: s2_keys[0].clone(),
        fa: last_on_fa,
        pitch: last_on_pitch,
    });
    for ti in 0..tail_keys.len() {
        let tid = new_tids[n_new + ti];
        s2_recs.push(NRec {
            tid,
            key: tail_keys[ti].clone(),
            fa: new_fas[n_new + ti],
            pitch: new_pitches[n_new + ti],
        });
    }
    let s2_fas: Vec<[i32; 8]> = s2_recs.iter().map(|r| r.fa).collect();
    let (raw2, tot2, dif2) = state_triples(bank, &s2_fas, &s2_keys[0][0], opening, None, 0.5);
    let flags2 = record_flags(bank, &s2_recs);
    let (mut f2, _o1, _o0) = allocate_interior_lengths_out_range_ex(
        &raw2,
        &tot2,
        &dif2,
        &flags2,
        dur_note,
        1,
        2 * m - 1,
        false,
        true,
    );
    rebalance_boundary_lengths(bank, &mut f2, &s2_recs);
    if f2.len() < 2 * m {
        f2.resize(2 * m, -1);
    }
    let last_main_idx = prev_len + n_new - 1;
    f2[0] = raw_main[2 * last_main_idx];
    f2[2 * m - 1] = tot2[2 * m - 1];
    // Fill pairs for new onset keys.
    for j in 0..n_new {
        let idx = prev_len + j;
        let (lead_len, tail_len) = if j + 1 < n_new {
            let lead_len = if f_main.get(2 * idx).copied().unwrap_or(-1) >= 0 {
                f_main[2 * idx]
            } else {
                raw_main[2 * idx]
            };
            let tail_len = if f_main.get(2 * idx + 1).copied().unwrap_or(-1) >= 0 {
                f_main[2 * idx + 1]
            } else {
                raw_main[2 * idx + 1]
            };
            (lead_len, tail_len)
        } else {
            let lead_len = if f_main.get(2 * idx).copied().unwrap_or(-1) >= 0 {
                f_main[2 * idx]
            } else {
                raw_main[2 * idx]
            };
            (lead_len, f2[1])
        };
        let (f8v, f9v, argsv) = if j + 1 == n_new {
            let (a, b) = state_factor_pair_opening(bank, &s2_recs[0].key[0], 0, opening);
            (a, b, calc_boundary_flags(&s2_recs, &f2, 0))
        } else {
            let (a, b) = state_factor_pair_opening(bank, &main_first, idx, opening);
            (a, b, calc_boundary_flags(&main_recs, &f_main, idx))
        };
        let tid = new_tids[j];
        final_pairs[tid] = Some(pair_info(lead_len, tail_len, f8v, f9v, argsv));
    }
    for r in 1..m {
        let (lead_len, tail_len) = if r + 1 < m {
            (f2[2 * r], f2[2 * r + 1])
        } else {
            (f2[2 * r], tot2[2 * m - 1])
        };
        let (f8v, f9v) = state_factor_pair_opening(bank, &s2_recs[0].key[0], r, opening);
        let argsv = calc_boundary_flags(&s2_recs, &f2, r);
        let tid = new_tids[n_new + (r - 1)];
        final_pairs[tid] = Some(pair_info(lead_len, tail_len, f8v, f9v, argsv));
    }
    let mut geom_incoming: Vec<(usize, Vec<String>)> = Vec::new();
    for i in 0..n_new {
        geom_incoming.push((new_tids[i], onset_keys[i].clone()));
    }
    let mut geom_tail: Vec<(usize, Vec<String>)> = Vec::new();
    for ti in 0..tail_keys.len() {
        geom_tail.push((new_tids[n_new + ti], tail_keys[ti].clone()));
    }
    let steady_ph = if find_table(bank, &[rows[nuc].clone()]).is_some() {
        Some(rows[nuc].clone())
    } else {
        None
    };
    // prev_stable_blk based on transition into last row.
    let sel_key_idx = if nuc + 1 < rows.len() && tail_keys.len() >= 2 {
        n_new + tail_keys.len() - 2
    } else {
        n_new - 1
    };
    let sel_tid = if sel_key_idx < n_new {
        new_tids[sel_key_idx]
    } else {
        new_tids[n_new + (sel_key_idx - n_new)]
    };
    if let Some(pi) = final_pairs.get(sel_tid).and_then(|v| *v) {
        let fa_ref = if sel_key_idx < n_new {
            new_fas[sel_key_idx]
        } else {
            new_fas[sel_key_idx]
        };
        let fa_diff = (fa_ref[7] - fa_ref[6]).max(0);
        let stable_off = pi.tail_len.min(fa_diff);
        prev_stable_blk = (note.sb as i64 + stable_off as i64).max(0) as u32;
    }
    let last_on_tid_for_a4 = new_tids[n_new - 1];
    let lead_len_0 = final_pairs
        .get(last_on_tid_for_a4)
        .and_then(|v| *v)
        .map(|p| p.lead_len)
        .unwrap_or(raw_main[2 * last_main_idx]);
    prev_c = Some(StateSim {
        recs: s2_recs,
        f: f2,
        lead_len_0,
    });
    prev_sb = note.sb;
    prev_eb = note.eb;
    prev_target = target;
    prev_last_ph = rows[rows.len() - 1].clone();
    prev_is_n = rows.last().map(|v| v == "N").unwrap_or(false);
    phrase_start_notes.push(false);
    geoms.push(NoteGeom {
        incoming: geom_incoming,
        tail: geom_tail,
        phrase_start: false,
        steady_ph,
        inc_fas: Vec::new(),
        inc_pitches: Vec::new(),
    });
    NotePrev {
        prev_c,
        prev_sb,
        prev_eb,
        prev_target,
        prev_last_ph,
        prev_is_n,
        prev_stable_blk,
    }
}

fn plan_single_note(
    bank: &DdiBank,
    notes: &[PlanNote],
    k: usize,
    note: &PlanNote,
    short_trig: &[bool],
    state: &mut PlannerState,
) {
    let mut final_pairs = std::mem::take(&mut state.final_pairs);
    let mut final_pitches = std::mem::take(&mut state.final_pitches);
    let mut geoms = std::mem::take(&mut state.geoms);
    let mut prev_c = state.prev_c.take();
    let mut prev_sb = state.prev_sb;
    let mut prev_eb = state.prev_eb;
    let mut prev_target = state.prev_target;
    let mut prev_last_ph = std::mem::take(&mut state.prev_last_ph);
    let mut prev_is_n = state.prev_is_n;
    let mut phrase_start_notes = std::mem::take(&mut state.phrase_start_notes);
    let mut prev_stable_blk = state.prev_stable_blk;
    macro_rules! finish_note {
        () => {{
            state.final_pairs = final_pairs;
            state.final_pitches = final_pitches;
            state.geoms = geoms;
            state.prev_c = prev_c;
            state.prev_sb = prev_sb;
            state.prev_eb = prev_eb;
            state.prev_target = prev_target;
            state.prev_last_ph = prev_last_ph;
            state.prev_is_n = prev_is_n;
            state.phrase_start_notes = phrase_start_notes;
            state.prev_stable_blk = prev_stable_blk;
            return;
        }};
    }

    if note.rows.is_empty() {
        phrase_start_notes.push(false);
        geoms.push(NoteGeom {
            incoming: Vec::new(),
            tail: Vec::new(),
            phrase_start: false,
            steady_ph: None,
            inc_fas: Vec::new(),
            inc_pitches: Vec::new(),
        });
        finish_note!();
    }
    let real_reset = k == 0
        || note.force_reset
        || (note.sb > prev_eb.saturating_add(GAP_BRIDGE)
            && !short_trig.get(k).copied().unwrap_or(false));
    let contiguous_prev = k > 0 && !real_reset;
    let prev_n_block = contiguous_prev && prev_is_n;
    let rows = &note.rows;
    let is_cv = rows.len() >= 2;
    let target = note.target;
    let opening = note.style.opening_field as f32;
    let onset_center = if contiguous_prev {
        prev_target
    } else {
        target - 75.0
    };

    let (pc_cur, lc_cur) = prefix_curves(notes, k);
    let range_start = if real_reset {
        let lo = (note.sb as i64 - 68).max(0);
        if k > 0 {
            lo.max(prev_eb as i64) as usize
        } else {
            lo as usize
        }
    } else {
        prev_stable_blk as usize
    };
    let range_end = note.eb as usize;
    let mut pmin_cur = f32::INFINITY;
    let mut pmax_cur = f32::NEG_INFINITY;
    if range_start < range_end {
        for bb in range_start..range_end.min(pc_cur.len()) {
            let v = pc_cur[bb];
            if v.is_finite() {
                if v < pmin_cur {
                    pmin_cur = v;
                }
                if v > pmax_cur {
                    pmax_cur = v;
                }
            }
        }
    }
    if !pmin_cur.is_finite() {
        pmin_cur = target;
        pmax_cur = target;
    }
    // Joint scoring for candidate selection: prefer the candidate near the
    // target pitch while penalising a pitch break with the previous state
    // record (scores the pitch/level curves against each state layer and
    // boundary).
    const SEL_CONTINUITY_W: f32 = 1.0 / 6.0;
    let sel = |key: &[String], center: f32, nb: Option<f32>| -> Option<[i32; 8]> {
        if let Some(nbp) = nb {
            let tab = find_table(bank, key)?;
            if tab.is_empty() {
                return None;
            }
            let ia = nearest_variant_idx(tab, pmin_cur);
            let ib = nearest_variant_idx(tab, pmax_cur);
            let lo = ia.min(ib);
            let hi = ia.max(ib);
            let mut best = lo;
            let mut bs = f32::INFINITY;
            for (idx, v) in tab.iter().enumerate().take(hi + 1).skip(lo) {
                let pe = if center >= v.pitch {
                    (center - v.pitch) * 0.85f32
                } else {
                    v.pitch - center
                };
                let sc = pe + SEL_CONTINUITY_W * (v.pitch - nbp).abs();
                if sc < bs {
                    bs = sc;
                    best = idx;
                }
            }
            Some(tab[best].frame_align)
        } else {
            selected_fa_range(bank, key, pmin_cur, pmax_cur, center)
                .or_else(|| selected_fa(bank, key, center))
        }
    };

    let first_sil_missing =
        rows.len() >= 2 && find_table(bank, &make_key("Sil", &rows[0])).is_none();
    let vowel_initial_multi = rows.len() == 2 && bank.in_group(&rows[0], "Vowels");
    let missing_internal = rows.len() >= 2
        && (1..=nuc_of(&rows, bank))
            .any(|i| find_table(bank, &make_key(&rows[i - 1], &rows[i])).is_none());
    if real_reset
        && (rows.len() > 2 || first_sil_missing || vowel_initial_multi || missing_internal)
    {
        let p = plan_reset_multi(
            bank,
            notes,
            k,
            note,
            rows,
            target,
            onset_center,
            opening,
            &pc_cur,
            &lc_cur,
            pmin_cur,
            pmax_cur,
            range_start,
            &sel,
            &mut final_pairs,
            &mut final_pitches,
            &mut geoms,
            &mut phrase_start_notes,
            prev_c,
            prev_sb,
            prev_eb,
            prev_target,
            prev_last_ph,
            prev_is_n,
            prev_stable_blk,
        );
        prev_c = p.prev_c;
        prev_sb = p.prev_sb;
        prev_eb = p.prev_eb;
        prev_target = p.prev_target;
        prev_last_ph = p.prev_last_ph;
        prev_is_n = p.prev_is_n;
        prev_stable_blk = p.prev_stable_blk;
        finish_note!();
    }
    if !real_reset && (rows.len() > 2 || vowel_initial_multi || missing_internal) {
        let p = plan_continuation_multi(
            bank,
            note,
            rows,
            target,
            opening,
            &pc_cur,
            &lc_cur,
            pmin_cur,
            pmax_cur,
            &sel,
            &mut final_pairs,
            &mut final_pitches,
            &mut geoms,
            &mut phrase_start_notes,
            prev_c,
            prev_sb,
            prev_eb,
            prev_target,
            prev_last_ph,
            prev_is_n,
            prev_stable_blk,
        );
        prev_c = p.prev_c;
        prev_sb = p.prev_sb;
        prev_eb = p.prev_eb;
        prev_target = p.prev_target;
        prev_last_ph = p.prev_last_ph;
        prev_is_n = p.prev_is_n;
        prev_stable_blk = p.prev_stable_blk;
        finish_note!();
    }
    let mut appended_keys: Vec<Vec<String>> = Vec::new();
    let mut appended_fas: Vec<[i32; 8]> = Vec::new();
    let mut appended_pitch_overrides: Vec<Option<f32>> = Vec::new();
    let mut keep_prev_full = false;
    let mut tail_fa_override: Option<[i32; 8]> = None;
    let mut tail_pitch_override: Option<f32> = None;

    if real_reset {
        if !is_cv {
            let v = rows[0].clone();
            let key = make_key("Sil", &v);
            let fa = sel(&key, onset_center, None).unwrap_or([0; 8]);
            let p = variant_pitch_by_fa_near(bank, &key, fa, onset_center);
            appended_keys.push(key);
            appended_fas.push(fa);
            appended_pitch_overrides.push(p);
        } else if rows.len() > 2 {
            let mut src = "Sil".to_string();
            for row in rows.iter() {
                let key = make_key(&src, row);
                let fa = sel(&key, onset_center, None).unwrap_or([0; 8]);
                let p = variant_pitch_by_fa_near(bank, &key, fa, onset_center);
                appended_keys.push(key);
                appended_fas.push(fa);
                appended_pitch_overrides.push(p);
                src = row.clone();
            }
        } else {
            let c = rows[0].clone();
            let v = rows[rows.len() - 1].clone();
            let k1 = make_key("Sil", &c);
            let k2 = make_key(&c, &v);
            let tail_key_r = make_key(&v, "Sil");
            let pre_start = range_start;
            let pre_end = note.sb as usize;
            let span_pre = (pre_end - pre_start).max(1);
            let cands_for = |key: &[String]| -> Vec<([i32; 8], f32)> {
                let mut out: Vec<([i32; 8], f32)> = Vec::new();
                if let Some(tab) = find_table(bank, key) {
                    if !tab.is_empty() {
                        let i1 = nearest_variant_idx(tab, pmin_cur.min(pmax_cur));
                        let i2 = nearest_variant_idx(tab, pmin_cur.max(pmax_cur));
                        let (lo, hi) = if i1 <= i2 { (i1, i2) } else { (i2, i1) };
                        for x in tab.iter().take(hi + 1).skip(lo) {
                            out.push((x.frame_align, x.pitch));
                        }
                    }
                }
                if out.is_empty() {
                    let fa = sel(key, target - 150.0, None).unwrap_or([0; 8]);
                    let p = variant_pitch_by_fa_near(bank, key, fa, target - 150.0)
                        .or_else(|| variant_pitch_by_fa(bank, key, fa))
                        .unwrap_or(0.0);
                    out.push((fa, p));
                }
                out
            };
            let c1 = cands_for(&k1);
            let c2 = cands_for(&k2);
            let c3 = cands_for(&tail_key_r);
            let dur_note = note.eb.saturating_sub(note.sb).max(1);
            let mut best_f1 = c1[0].0;
            let mut best_p1 = c1[0].1;
            let mut best_f2 = c2[0].0;
            let mut best_p2 = c2[0].1;
            let mut best_f3 = c3[0].0;
            let mut best_p3 = c3[0].1;
            let mut best_sc = f32::INFINITY;
            for &(fa1, p1v) in &c1 {
                for &(fa2, p2v) in &c2 {
                    // Pre/trial state for the [k1, k2] transition.
                    let recs_pre = [
                        NRec {
                            tid: 0,
                            key: k1.clone(),
                            fa: fa1,
                            pitch: p1v,
                        },
                        NRec {
                            tid: 1,
                            key: k2.clone(),
                            fa: fa2,
                            pitch: p2v,
                        },
                    ];
                    let (raw_pre, tot_pre, dif_pre) =
                        state_triples(bank, &[fa1, fa2], "Sil", 1.0, None, 0.5);
                    let fl_pre = flags_for_recs(bank, &recs_pre);
                    let (f_pre, out1_pre, out0_pre) = allocate_interior_lengths_out_range_ex(
                        &raw_pre,
                        &tot_pre,
                        &dif_pre,
                        &fl_pre,
                        span_pre as i32,
                        0,
                        3,
                        true,
                        false,
                    );
                    let f0_pre = trial_reset_state_score(
                        &f_pre,
                        &[p1v, p2v],
                        0,
                        3,
                        pre_start as i64,
                        note.sb as i64,
                        &pc_cur,
                        &lc_cur,
                        30.0,
                        true,
                        out0_pre,
                        2,
                    );
                    for &(fa3, p3v) in &c3 {
                        // note state [k2, tail]
                        let recs_note = [
                            NRec {
                                tid: 0,
                                key: k2.clone(),
                                fa: fa2,
                                pitch: p2v,
                            },
                            NRec {
                                tid: 1,
                                key: tail_key_r.clone(),
                                fa: fa3,
                                pitch: p3v,
                            },
                        ];
                        let (raw_n, tot_n, dif_n) =
                            state_triples(bank, &[fa2, fa3], &c, 1.0, None, 0.5);
                        let fl_n = flags_for_recs(bank, &recs_note);
                        let (f_n, out1_n, out0_n) = allocate_interior_lengths_out_range_ex(
                            &raw_n,
                            &tot_n,
                            &dif_n,
                            &fl_n,
                            dur_note as i32,
                            1,
                            3,
                            false,
                            true,
                        );
                        let f0_note = trial_reset_state_score(
                            &f_n,
                            &[p2v, p3v],
                            1,
                            3,
                            note.sb as i64,
                            note.eb as i64,
                            &pc_cur,
                            &lc_cur,
                            30.0,
                            false,
                            out0_n,
                            2,
                        );
                        let sum_pre: f32 = (0..3).map(|j| f_pre[j].max(0) as f32).sum();
                        let sum_note: f32 = (1..3).map(|j| f_n[j].max(0) as f32).sum();
                        let w0 = sum_pre + sum_note;
                        let f0_tot = if w0 > 0.0 {
                            (f0_pre * sum_pre + f0_note * sum_note) / w0
                        } else {
                            0.0
                        };
                        let wl0 = span_pre as f32;
                        let wl1 = dur_note as f32;
                        let f1_tot = if wl0 + wl1 > 0.0 {
                            (out1_pre * wl0 + out1_n * wl1) / (wl0 + wl1)
                        } else {
                            0.0
                        };
                        let sc = f0_tot + f1_tot;
                        if sc < best_sc {
                            best_sc = sc;
                            best_f1 = fa1;
                            best_p1 = p1v;
                            best_f2 = fa2;
                            best_p2 = p2v;
                            best_f3 = fa3;
                            best_p3 = p3v;
                        }
                    }
                }
            }
            let f1 = best_f1;
            let f2 = best_f2;
            tail_fa_override = Some(best_f3);
            tail_pitch_override = Some(best_p3);
            let p1 = Some(best_p1);
            let p2 = Some(best_p2);
            appended_keys.push(k1);
            appended_keys.push(k2);
            appended_fas.push(f1);
            appended_fas.push(f2);
            appended_pitch_overrides.push(p1);
            appended_pitch_overrides.push(p2);
        }
    } else {
        let mut src = prev_last_ph.clone();
        if prev_n_block {
            let first_target = rows[0].clone();
            let direct = make_key("N", &first_target);
            if find_table(bank, &direct).is_some() {
                src = "N".to_string();
            } else {
                src = "Sil".to_string();
                keep_prev_full = true;
            }
        }
        let nb_prev = if let Some(prev) = prev_c.as_ref() {
            let base_rec = if keep_prev_full {
                prev.recs.last()
            } else if prev.recs.len() >= 2 {
                Some(&prev.recs[prev.recs.len() - 2])
            } else {
                None
            };
            base_rec.and_then(|r| variant_pitch_by_fa(bank, &r.key, r.fa))
        } else {
            None
        };
        if !is_cv {
            let v = rows[0].clone();
            let key = make_key(&src, &v);
            let sel_center = 0.5 * (prev_target + target);
            let mut fa = sel(&key, sel_center, nb_prev).unwrap_or([0; 8]);
            let mut fa_pitch = variant_pitch_by_fa_near(bank, &key, fa, sel_center)
                .or_else(|| variant_pitch_by_fa(bank, &key, fa))
                .unwrap_or(0.0);
            if nb_prev.is_some() && prev_c.is_some() {
                if let Some(tab) = find_table(bank, &key) {
                    if !tab.is_empty() {
                        let ia = nearest_variant_idx(tab, pmin_cur);
                        let ib = nearest_variant_idx(tab, pmax_cur);
                        let lo = ia.min(ib);
                        let hi = ia.max(ib);
                        let mut cands: Vec<([i32; 8], f32)> = Vec::new();
                        for x in tab.iter().take(hi + 1).skip(lo) {
                            cands.push((x.frame_align, x.pitch));
                        }
                        if cands.is_empty() {
                            cands.push((fa, fa_pitch));
                        }
                        let tail_key_t = make_key(&v, "Sil");
                        let mut c3: Vec<([i32; 8], f32)> = Vec::new();
                        if let Some(tb) = find_table(bank, &tail_key_t) {
                            if !tb.is_empty() {
                                let ja = nearest_variant_idx(tb, pmin_cur);
                                let jb = nearest_variant_idx(tb, pmax_cur);
                                let jlo = ja.min(jb);
                                let jhi = ja.max(jb);
                                for x in tb.iter().take(jhi + 1).skip(jlo) {
                                    if !c3.iter().any(|(f, _)| *f == x.frame_align) {
                                        c3.push((x.frame_align, x.pitch));
                                    }
                                }
                            }
                        }
                        if !c3.is_empty() {
                            let nom_a = (note.sb as i64 - prev_stable_blk as i64).max(0);
                            let nom_b = note.eb.saturating_sub(note.sb) as i64;
                            let prev_state = prev_c.as_ref().unwrap();
                            let nkeep = if keep_prev_full {
                                prev_state.recs.len()
                            } else {
                                prev_state.recs.len().saturating_sub(1)
                            };
                            let prefix: Vec<NRec> = prev_state.recs[..nkeep].to_vec();
                            let mut best_sc = f32::INFINITY;
                            let mut best_fa = fa;
                            let mut best_pitch = fa_pitch;
                            let mut best_tail = None;
                            let mut best_tail_pitch = None;
                            for &(f, pv) in &cands {
                                let mut pre_recs = prefix.clone();
                                pre_recs.push(NRec {
                                    tid: 0,
                                    key: key.clone(),
                                    fa: f,
                                    pitch: pv,
                                });
                                for &(fa3, tp3) in &c3 {
                                    let app = vec![(key.clone(), f, pv)];
                                    let (pairs, pf_out1, cf_out1, tail_pair, pf, p_pitches) =
                                        simulate_cont_pairs(
                                            bank,
                                            prev_state,
                                            prev_stable_blk,
                                            note,
                                            &app,
                                            &tail_key_t,
                                            fa3,
                                            tp3,
                                            keep_prev_full,
                                            true,
                                        );
                                    let (_a4, tail_len) = pairs[0];
                                    let l1 = tail_len.max(0) as i64;
                                    let l2 = tail_pair.0.max(0) as i64;
                                    let total = l1 + l2;
                                    let np = pf.len() / 2;
                                    let base = np.saturating_sub(1);
                                    let range_start_pre = 2 * base;
                                    let range_end_pre = 2 * np - 1;
                                    let mut sum_a = 0i64;
                                    for j in range_start_pre..range_end_pre.min(pf.len()) {
                                        sum_a += pf[j].max(0) as i64;
                                    }
                                    let adj_pre = adjacency_penalty(
                                        &pre_recs,
                                        range_start_pre,
                                        range_end_pre,
                                        None,
                                        Some(2),
                                    );
                                    let block_start_pre = (note.sb as i64 - nom_a).max(0);
                                    let f0_pre = trial_state_score(
                                        &pf,
                                        &p_pitches,
                                        range_start_pre,
                                        range_end_pre,
                                        block_start_pre,
                                        note.sb as i64,
                                        &pc_cur,
                                        &lc_cur,
                                        adj_pre,
                                    );
                                    let cf_small = [0i32, l1 as i32, l2 as i32, 0i32];
                                    let note_pitches = [pv, tp3];
                                    let note_recs = [
                                        NRec {
                                            tid: 0,
                                            key: key.clone(),
                                            fa: f,
                                            pitch: pv,
                                        },
                                        NRec {
                                            tid: 1,
                                            key: tail_key_t.clone(),
                                            fa: fa3,
                                            pitch: tp3,
                                        },
                                    ];
                                    let adj_note =
                                        adjacency_penalty(&note_recs, 1, 3, Some(np), None);
                                    let f0_note = trial_state_score(
                                        &cf_small,
                                        &note_pitches,
                                        1,
                                        3,
                                        note.sb as i64,
                                        note.eb as i64,
                                        &pc_cur,
                                        &lc_cur,
                                        adj_note,
                                    );
                                    let sum_a_f = sum_a.max(0) as f32;
                                    let sum_b = total.max(0) as f32;
                                    let f0 = if sum_a_f + sum_b > 0.0 {
                                        (f0_pre * sum_a_f + f0_note * sum_b) / (sum_a_f + sum_b)
                                    } else {
                                        0.0
                                    };
                                    let f1v = if nom_a + nom_b > 0 {
                                        (pf_out1 * nom_a as f32 + cf_out1 * nom_b as f32)
                                            / (nom_a + nom_b) as f32
                                    } else {
                                        0.0
                                    };
                                    let sc = f0 + f1v;
                                    if sc < best_sc {
                                        best_sc = sc;
                                        best_fa = f;
                                        best_pitch = pv;
                                        best_tail = Some(fa3);
                                        best_tail_pitch = Some(tp3);
                                    }
                                }
                            }
                            if best_tail.is_some() {
                                fa = best_fa;
                                fa_pitch = best_pitch;
                                tail_fa_override = best_tail;
                                tail_pitch_override = best_tail_pitch;
                            }
                        }
                    }
                }
            }
            appended_keys.push(key);
            appended_fas.push(fa);
            appended_pitch_overrides.push(Some(fa_pitch));
        } else {
            let c = rows[0].clone();
            let v = rows[rows.len() - 1].clone();
            let k1 = make_key(&src, &c);
            let k2 = make_key(&c, &v);
            let mut center1 = prev_target;
            {
                let bs = prev_sb as usize;
                let be = note.sb as usize;
                let mut sum = 0.0f64;
                let mut cnt = 0usize;
                for bb in bs..be.min(pc_cur.len()) {
                    let x = pc_cur[bb];
                    if x.is_finite() {
                        sum += x as f64;
                        cnt += 1;
                    }
                }
                if cnt > 0 {
                    center1 = (sum / cnt as f64) as f32;
                }
            }
            let mut f1 = sel(&k1, center1, nb_prev).unwrap_or([0; 8]);
            let pv1_initial = variant_pitch_by_fa_near(bank, &k1, f1, center1)
                .or_else(|| variant_pitch_by_fa(bank, &k1, f1));
            let nb1 = pv1_initial.or(nb_prev);
            let mut center2 = target;
            {
                let bs = note.sb as usize;
                let be = note.eb as usize;
                let mut sum = 0.0f64;
                let mut cnt = 0usize;
                for bb in bs..be.min(pc_cur.len()) {
                    let x = pc_cur[bb];
                    if x.is_finite() {
                        sum += x as f64;
                        cnt += 1;
                    }
                }
                if cnt > 0 {
                    center2 = (sum / cnt as f64) as f32;
                }
            }
            let mut f2 = sel(&k2, center2, nb1).unwrap_or([0; 8]);
            let pv2_initial = variant_pitch_by_fa_near(bank, &k2, f2, center2)
                .or_else(|| variant_pitch_by_fa(bank, &k2, f2));
            let mut f1_pitch_sel: Option<f32> = pv1_initial;
            let mut f2_pitch_sel: Option<f32> = pv2_initial;
            if prev_c.is_some() {
                if let Some(tab) = find_table(bank, &k2) {
                    if !tab.is_empty() {
                        let ia = nearest_variant_idx(tab, pmin_cur);
                        let ib = nearest_variant_idx(tab, pmax_cur);
                        let lo = ia.min(ib);
                        let hi = ia.max(ib);
                        let mut cands: Vec<([i32; 8], f32)> = Vec::new();
                        for x in tab.iter().take(hi + 1).skip(lo) {
                            cands.push((x.frame_align, x.pitch));
                        }
                        let tail_key_t = make_key(&v, "Sil");
                        let tail_fa_t = sel(&tail_key_t, target, None).unwrap_or([0; 8]);
                        let mk_cands = |key: &[String]| -> Vec<([i32; 8], f32)> {
                            let mut out: Vec<([i32; 8], f32)> = Vec::new();
                            if let Some(tb) = find_table(bank, key) {
                                if !tb.is_empty() {
                                    let ia = nearest_variant_idx(tb, pmin_cur);
                                    let ib = nearest_variant_idx(tb, pmax_cur);
                                    let lo = ia.min(ib);
                                    let hi = ia.max(ib);
                                    for x in tb.iter().take(hi + 1).skip(lo) {
                                        out.push((x.frame_align, x.pitch));
                                    }
                                }
                            }
                            out
                        };
                        let pv1_base = variant_pitch_by_fa_near(bank, &k1, f1, center1)
                            .or_else(|| variant_pitch_by_fa(bank, &k1, f1));
                        let mut cands1: Vec<([i32; 8], f32)> = mk_cands(&k1);
                        if cands1.is_empty() {
                            cands1.push((f1, pv1_base.unwrap_or(0.0)));
                        }
                        let tail_pv_base =
                            variant_pitch_by_fa_near(bank, &tail_key_t, tail_fa_t, target)
                                .or_else(|| variant_pitch_by_fa(bank, &tail_key_t, tail_fa_t));
                        let mut tail_cands: Vec<([i32; 8], f32)> = mk_cands(&tail_key_t);
                        if tail_cands.is_empty() {
                            tail_cands.push((tail_fa_t, tail_pv_base.unwrap_or(0.0)));
                        }
                        let pp_prev = prev_c.as_ref().and_then(|p| {
                            p.recs
                                .last()
                                .and_then(|r| variant_pitch_by_fa(bank, &r.key, r.fa))
                        });
                        let a5prev = prev_c
                            .as_ref()
                            .map(|p| {
                                let n = p.f.len();
                                if n >= 2 { p.f[n - 1] } else { 0 }
                            })
                            .unwrap_or(0);
                        let mut best_sc = f32::INFINITY;
                        for &(fa1, pv1_val) in &cands1 {
                            for &(f, pv) in &cands {
                                for &(tail_fa_c, tp_c) in &tail_cands {
                                    let app = vec![(k1.clone(), fa1, pv1_val), (k2.clone(), f, pv)];
                                    let (pairs, pf_out1, cf_out1, tail_pair, pf, p_pitches) =
                                        simulate_cont_pairs(
                                            bank,
                                            prev_c.as_ref().unwrap(),
                                            prev_stable_blk,
                                            note,
                                            &app,
                                            &tail_key_t,
                                            tail_fa_c,
                                            tp_c,
                                            keep_prev_full,
                                            true,
                                        );
                                    let (_a4_2, a5_2) = pairs[1];
                                    let (ta4, _ta5) = tail_pair;
                                    let l1 = a5_2.max(0) as i64;
                                    let l2 = ta4.max(0) as i64;
                                    let total = l1 + l2;
                                    let np = pf.len() / 2;
                                    let range_start_pre = if 2 * np - 1 > 2 {
                                        2
                                    } else {
                                        2 * np.saturating_sub(2)
                                    };
                                    let range_end_pre = 2 * np - 1;
                                    let mut sum_a = 0i64;
                                    for j in range_start_pre..range_end_pre.min(pf.len()) {
                                        sum_a += pf[j].max(0) as i64;
                                    }
                                    let nom_a = (note.sb as i64 - prev_stable_blk as i64).max(0);
                                    let nom_b = note.eb.saturating_sub(note.sb) as i64;
                                    // Build p_recs-like key list for adjacency count.
                                    let mut pre_recs_keys: Vec<NRec> = Vec::new();
                                    if let Some(pv) = prev_c.as_ref() {
                                        let nkeep = if keep_prev_full {
                                            pv.recs.len()
                                        } else {
                                            pv.recs.len().saturating_sub(1)
                                        };
                                        pre_recs_keys.extend_from_slice(&pv.recs[..nkeep]);
                                    }
                                    pre_recs_keys.push(NRec {
                                        tid: 0,
                                        key: k1.clone(),
                                        fa: fa1,
                                        pitch: pv1_val,
                                    });
                                    pre_recs_keys.push(NRec {
                                        tid: 1,
                                        key: k2.clone(),
                                        fa: f,
                                        pitch: pv,
                                    });
                                    let adj_pre = adjacency_penalty(
                                        &pre_recs_keys,
                                        range_start_pre,
                                        range_end_pre,
                                        None,
                                        Some(2),
                                    );
                                    let block_start_pre = (note.sb as i64 - nom_a).max(0);
                                    let f0_pre = trial_state_score(
                                        &pf,
                                        &p_pitches,
                                        range_start_pre,
                                        range_end_pre,
                                        block_start_pre,
                                        note.sb as i64,
                                        &pc_cur,
                                        &lc_cur,
                                        adj_pre,
                                    );
                                    let cf_small = [0i32, l1 as i32, l2 as i32, 0i32];
                                    let note_pitches = [pv, tp_c];
                                    let note_recs_keys = [
                                        NRec {
                                            tid: 0,
                                            key: k2.clone(),
                                            fa: f,
                                            pitch: pv,
                                        },
                                        NRec {
                                            tid: 1,
                                            key: tail_key_t.clone(),
                                            fa: tail_fa_c,
                                            pitch: tp_c,
                                        },
                                    ];
                                    let adj_note =
                                        adjacency_penalty(&note_recs_keys, 1, 3, Some(np), None);
                                    let f0_note = trial_state_score(
                                        &cf_small,
                                        &note_pitches,
                                        1,
                                        3,
                                        note.sb as i64,
                                        note.eb as i64,
                                        &pc_cur,
                                        &lc_cur,
                                        adj_note,
                                    );
                                    let sum_a_f = sum_a.max(0) as f32;
                                    let sum_b = total.max(0) as f32;
                                    let f0 = if sum_a_f + sum_b > 0.0 {
                                        (f0_pre * sum_a_f + f0_note * sum_b) / (sum_a_f + sum_b)
                                    } else {
                                        0.0
                                    };
                                    let f1v = if nom_a + nom_b > 0 {
                                        (pf_out1 * nom_a as f32 + cf_out1 * nom_b as f32)
                                            / (nom_a + nom_b) as f32
                                    } else {
                                        0.0
                                    };
                                    let sc = f0 + f1v;
                                    let _ = (pp_prev, a5prev);
                                    if sc < best_sc {
                                        best_sc = sc;
                                        f1 = fa1;
                                        f2 = f;
                                        f1_pitch_sel = Some(pv1_val);
                                        f2_pitch_sel = Some(pv);
                                        tail_fa_override = Some(tail_fa_c);
                                        tail_pitch_override = Some(tp_c);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            appended_keys.push(k1);
            appended_keys.push(k2);
            appended_fas.push(f1);
            appended_fas.push(f2);
            appended_pitch_overrides.push(f1_pitch_sel);
            appended_pitch_overrides.push(f2_pitch_sel);
        }
    }

    let mut appended_recs: Vec<NRec> = Vec::new();
    let mut last_appended_tid: Option<usize> = None;
    for ((key, fa), pitch_ovr) in appended_keys
        .into_iter()
        .zip(appended_fas.into_iter())
        .zip(appended_pitch_overrides.into_iter())
    {
        let tid = final_pairs.len();
        final_pairs.push(None);
        final_pitches.push(None);
        last_appended_tid = Some(tid);
        let pitch = pitch_ovr.unwrap_or_else(|| variant_pitch_by_fa(bank, &key, fa).unwrap_or(0.0));
        final_pitches[tid] = Some(pitch);
        appended_recs.push(NRec {
            tid,
            key,
            fa,
            pitch,
        });
    }
    let last_ph = rows[rows.len() - 1].clone();
    let tail_key = make_key(&last_ph, "Sil");
    let tail_fa =
        tail_fa_override.unwrap_or_else(|| sel(&tail_key, target, None).unwrap_or([0; 8]));
    let tail_tid = final_pairs.len();
    final_pairs.push(None);
    final_pitches.push(None);
    let tail_pitch = tail_pitch_override.unwrap_or_else(|| {
        variant_pitch_by_fa_near(bank, &tail_key, tail_fa, target)
            .or_else(|| variant_pitch_by_fa(bank, &tail_key, tail_fa))
            .unwrap_or(0.0)
    });
    final_pitches[tail_tid] = Some(tail_pitch);
    let tail_rec = NRec {
        tid: tail_tid,
        key: tail_key.clone(),
        fa: tail_fa,
        pitch: tail_pitch,
    };

    let mut geom_incoming: Vec<(usize, Vec<String>)> = Vec::new();
    if keep_prev_full {
        if let Some(pc) = prev_c.as_ref() {
            if let Some(pr) = pc.recs.last() {
                geom_incoming.push((pr.tid, pr.key.clone()));
            }
        }
    }
    for r in &appended_recs {
        geom_incoming.push((r.tid, r.key.clone()));
    }

    if real_reset {
        if !is_cv {
            let recs = vec![appended_recs[0].clone(), tail_rec.clone()];
            let fas: Vec<[i32; 8]> = recs.iter().map(|r| r.fa).collect();
            let first = recs[0].key[0].clone();
            let (raw, tot, dif) = state_triples(bank, &fas, &first, opening, None, 0.5);
            let flags = record_flags(bank, &recs);
            let budget = note.eb.saturating_sub(note.sb) as i32;
            let mut f = allocate_interior_lengths(&raw, &tot, &dif, &flags, budget);
            rebalance_boundary_lengths(bank, &mut f, &recs);
            let n = recs.len();
            // Reset single-vowel pre-roll uses the temp-state `tot` width.
            let lead_len_0 = tot[0];
            f[0] = lead_len_0;
            f[2 * n - 1] = tot[2 * n - 1];
            let (f8a, f9a) = state_factor_pair_opening(bank, &first, 0, opening);
            let (f8b, f9b) = state_factor_pair_opening(bank, &first, 1, opening);
            let argsa = calc_boundary_flags(&recs, &f, 0);
            let argsb = calc_boundary_flags(&recs, &f, 1);
            final_pairs[recs[0].tid] = Some(pair_info(f[0], f[1], f8a, f9a, argsa));
            final_pairs[recs[1].tid] = Some(pair_info(f[2], f[3], f8b, f9b, argsb));
            prev_c = Some(StateSim {
                recs,
                f,
                lead_len_0,
            });
        } else if rows.len() > 2 {
            let (raw_tmp, _tot_tmp, _) = state_triples(
                bank,
                &[appended_recs[0].fa, appended_recs[1].fa],
                "Sil",
                1.0,
                Some(1),
                velocity_arg4(note.velocity),
            );
            let tmp_recs = [appended_recs[0].clone(), appended_recs[1].clone()];
            let argst = calc_boundary_flags(&tmp_recs, &raw_tmp, 0);
            final_pairs[appended_recs[0].tid] =
                Some(pair_info(raw_tmp[0], raw_tmp[1], 1.0, 1.0, argst));
            let carry_a4 = raw_tmp[2];
            let mut recs: Vec<NRec> = appended_recs[1..].to_vec();
            recs.push(tail_rec.clone());
            let fas: Vec<[i32; 8]> = recs.iter().map(|r| r.fa).collect();
            let first = recs[0].key[0].clone();
            let (raw, tot, dif) = state_triples(bank, &fas, &first, opening, None, 0.5);
            let flags = record_flags(bank, &recs);
            let budget = note.eb.saturating_sub(note.sb) as i32;
            let mut f = allocate_interior_lengths(&raw, &tot, &dif, &flags, budget);
            rebalance_boundary_lengths(bank, &mut f, &recs);
            let n = recs.len();
            f[0] = carry_a4;
            f[2 * n - 1] = tot[2 * n - 1];
            for i in 0..n {
                let (f8v, f9v) = state_factor_pair_opening(bank, &first, i, opening);
                let argsv = calc_boundary_flags(&recs, &f, i);
                final_pairs[recs[i].tid] = Some(pair_info(f[2 * i], f[2 * i + 1], f8v, f9v, argsv));
            }
            prev_c = Some(StateSim {
                recs,
                f,
                lead_len_0: carry_a4,
            });
        } else {
            let (raw_tmp, tot_tmp, _) = state_triples(
                bank,
                &[appended_recs[0].fa, appended_recs[1].fa],
                "Sil",
                1.0,
                Some(1),
                velocity_arg4(note.velocity),
            );
            let tmp_recs = [appended_recs[0].clone(), appended_recs[1].clone()];
            let argst = calc_boundary_flags(&tmp_recs, &raw_tmp, 0);
            final_pairs[appended_recs[0].tid] =
                Some(pair_info(tot_tmp[0], tot_tmp[1], 1.0, 1.0, argst));
            let carry_a4 = tot_tmp[2];
            let recs = vec![appended_recs[1].clone(), tail_rec.clone()];
            let fas: Vec<[i32; 8]> = recs.iter().map(|r| r.fa).collect();
            let first = recs[0].key[0].clone();
            let (raw, tot, dif) = state_triples(bank, &fas, &first, opening, None, 0.5);
            let flags = record_flags(bank, &recs);
            let budget = note.eb.saturating_sub(note.sb) as i32;
            let mut f = allocate_interior_lengths(&raw, &tot, &dif, &flags, budget);
            rebalance_boundary_lengths(bank, &mut f, &recs);
            let n = recs.len();
            f[0] = carry_a4;
            f[2 * n - 1] = tot[2 * n - 1];
            let (f8a, f9a) = state_factor_pair_opening(bank, &first, 0, opening);
            let (f8b, f9b) = state_factor_pair_opening(bank, &first, 1, opening);
            let argsa = calc_boundary_flags(&recs, &f, 0);
            let argsb = calc_boundary_flags(&recs, &f, 1);
            final_pairs[recs[0].tid] = Some(pair_info(f[0], f[1], f8a, f9a, argsa));
            final_pairs[recs[1].tid] = Some(pair_info(f[2], f[3], f8b, f9b, argsb));
            prev_c = Some(StateSim {
                recs,
                f,
                lead_len_0: carry_a4,
            });
        }
    } else {
        let prev = prev_c.as_ref().unwrap();
        let mut p_recs: Vec<NRec> = if keep_prev_full {
            prev.recs.clone()
        } else {
            prev.recs[..prev.recs.len() - 1].to_vec()
        };
        p_recs.extend_from_slice(&appended_recs);
        let np = p_recs.len();
        let p_fas: Vec<[i32; 8]> = p_recs.iter().map(|r| r.fa).collect();
        let p_first = p_recs[0].key[0].clone();
        let first_scaled_index = if np >= 3 {
            Some((2 * np - 3) as i32)
        } else {
            None
        };
        let lead_len_factor = velocity_arg4(note.velocity);
        let (raw, tot, dif) = state_triples(
            bank,
            &p_fas,
            &p_first,
            opening,
            first_scaled_index,
            lead_len_factor,
        );
        let flags = record_flags(bank, &p_recs);
        let mut pf = if prev_sb == 0 && 2 * np > 2 {
            // Special case when the previous note starts at block 0: its
            // first state record is preserved, and only the new tail of the
            // state is allocated, with the budget measured from the end of
            // that preserved record's second slot.
            let budget_p = (note.sb as i64 - (prev_sb as i64 + prev.f[1] as i64)).max(0) as i32;
            let (mut f, _) = allocate_interior_lengths_out_range(
                &raw,
                &tot,
                &dif,
                &flags,
                budget_p,
                2,
                2 * np - 1,
            );
            f[0] = prev.f[0];
            f[1] = prev.f[1];
            f
        } else {
            let budget_p = (note.sb as i64 - prev_sb as i64).max(0) as i32;
            let mut f = allocate_interior_lengths(&raw, &tot, &dif, &flags, budget_p);
            f[0] = prev.lead_len_0;
            f
        };
        rebalance_boundary_lengths(bank, &mut pf, &p_recs);
        for idx in 0..np.saturating_sub(1) {
            let (f8v, f9v) = state_factor_pair_opening(bank, &p_first, idx, opening);
            let argsv = calc_boundary_flags(&p_recs, &pf, idx);
            final_pairs[p_recs[idx].tid] =
                Some(pair_info(pf[2 * idx], pf[2 * idx + 1], f8v, f9v, argsv));
        }
        let last_rec = appended_recs.last().unwrap().clone();
        let c_recs = vec![last_rec.clone(), tail_rec.clone()];
        let c_fas: Vec<[i32; 8]> = c_recs.iter().map(|r| r.fa).collect();
        let c_first = last_rec.key[0].clone();
        let c_dst_vowel = c_recs
            .first()
            .and_then(|r| r.key.get(1))
            .map(|d| bank.in_group(d, "Vowels") || d == "N")
            .unwrap_or(false);
        let category_weight = if c_dst_vowel { opening } else { 1.0 };
        let (craw, ctot, cdif) = state_triples(bank, &c_fas, &c_first, category_weight, None, 0.5);
        let cflags = record_flags(bank, &c_recs);
        let budget_c = note.eb.saturating_sub(note.sb) as i32;
        let mut cf = allocate_interior_lengths(&craw, &ctot, &cdif, &cflags, budget_c);
        rebalance_boundary_lengths(bank, &mut cf, &c_recs);
        let c_a4_0 = pf[2 * (np - 1)];
        let cn = c_recs.len();
        cf[0] = c_a4_0;
        cf[2 * cn - 1] = craw[2 * cn - 1];
        for idx in 0..cn {
            let (f8v, f9v) = state_factor_pair_opening(bank, &c_first, idx, category_weight);
            let argsv = calc_boundary_flags(&c_recs, &cf, idx);
            final_pairs[c_recs[idx].tid] =
                Some(pair_info(cf[2 * idx], cf[2 * idx + 1], f8v, f9v, argsv));
        }
        prev_c = Some(StateSim {
            recs: c_recs,
            f: cf,
            lead_len_0: c_a4_0,
        });
    }

    phrase_start_notes.push(real_reset);
    geoms.push(NoteGeom {
        incoming: geom_incoming,
        tail: vec![(tail_tid, tail_key)],
        phrase_start: real_reset,
        steady_ph: None,
        inc_fas: appended_recs.iter().map(|r| r.fa).collect(),
        inc_pitches: appended_recs.iter().map(|r| r.pitch).collect(),
    });
    if let Some(tid) = last_appended_tid {
        if let Some(pi) = final_pairs.get(tid).and_then(|v| *v) {
            let tail_len = pi.tail_len;
            let fa_diff = appended_recs
                .last()
                .map(|r| (r.fa[7] - r.fa[6]).max(0))
                .unwrap_or(tail_len);
            let stable_off = tail_len.min(fa_diff);
            prev_stable_blk = (note.sb as i64 + stable_off as i64).max(0) as u32;
        }
    }
    prev_sb = note.sb;
    prev_eb = note.eb;
    prev_target = target;
    prev_last_ph = last_ph;
    prev_is_n = rows.last().map(|v| v == "N").unwrap_or(false);

    finish_note!();
}

fn compress_short_gaps(
    bank: &DdiBank,
    notes: &[PlanNote],
    geoms: &[NoteGeom],
    phrase_start_notes: &[bool],
    final_pairs: &mut [Option<PairInfo>],
) {
    // Short-gap compression. The previous note's tail shares the free gap with
    // the next note's onset chain; the onset chain interior elements are
    // allocated with the remaining budget, then rebalanced.
    let clip_enabled = !crate::config::flag("V4_NO_CLIP");
    for k in 0..notes.len().saturating_sub(1) {
        if !clip_enabled {
            break;
        }
        if !phrase_start_notes[k + 1] {
            continue;
        }
        if notes[k + 1].force_reset {
            continue;
        }
        if geoms[k].tail.is_empty() || geoms[k + 1].incoming.is_empty() {
            continue;
        }
        if geoms[k + 1].incoming[0].1.first().map(|x| x.as_str()) != Some("Sil") {
            continue;
        }
        let inc_n = geoms[k + 1].incoming.len();
        if geoms[k + 1].inc_fas.len() != inc_n || geoms[k + 1].inc_pitches.len() != inc_n {
            continue;
        }
        let prev_eb = notes[k].eb as i64;
        let next_sb = notes[k + 1].sb as i64;
        let tail_pos = geoms[k]
            .tail
            .iter()
            .rposition(|(_, key)| key.len() >= 2 && key[1] == "Sil");
        let Some(tp) = tail_pos else {
            continue;
        };
        let tail_tid = geoms[k].tail[tp].0;
        let Some(mut tail_pair) = final_pairs.get(tail_tid).and_then(|v| *v) else {
            continue;
        };
        let a5_old = tail_pair.tail_len;
        // Rebuild onset state from raw DDI records.
        let mut recs_on: Vec<NRec> = Vec::with_capacity(inc_n);
        let mut tids: Vec<usize> = Vec::with_capacity(inc_n);
        let mut old_pairs: Vec<PairInfo> = Vec::with_capacity(inc_n);
        for ii in 0..inc_n {
            let (tid, key) = &geoms[k + 1].incoming[ii];
            let Some(pi) = final_pairs.get(*tid).and_then(|v| *v) else {
                continue;
            };
            recs_on.push(NRec {
                tid: *tid,
                key: key.clone(),
                fa: geoms[k + 1].inc_fas[ii],
                pitch: geoms[k + 1].inc_pitches[ii],
            });
            tids.push(*tid);
            old_pairs.push(pi);
        }
        if recs_on.len() != inc_n {
            continue;
        }
        let fas: Vec<[i32; 8]> = recs_on.iter().map(|r| r.fa).collect();
        let first_ph = recs_on[0].key.get(0).map(|x| x.as_str()).unwrap_or("Sil");
        let (raw_on, tot_on, dif_on) = state_triples(
            bank,
            &fas,
            first_ph,
            1.0,
            Some(1),
            velocity_arg4(notes[k + 1].velocity),
        );
        let flags_on = record_flags(bank, &recs_on);
        let mut interior_tot = 0i64;
        for ei in 1..(2 * inc_n - 1) {
            if ei < tot_on.len() {
                interior_tot += tot_on[ei] as i64;
            }
        }
        // Short-gap layout: interior onset starts at
        // I = max(sb - interior_tot, prev_eb + a5_old). The excess `diff`
        // is split between the clipped tail (ceil) and the first pair's a4
        // (floor).
        let i_base = next_sb - interior_tot;
        let tail_full_end = prev_eb + a5_old as i64;
        let diff = i_base - tail_full_end;
        let a5_new = ((diff + 1).div_euclid(2)).clamp(0, a5_old as i64) as i32;
        let lead_len_0 = diff
            .div_euclid(2)
            .clamp(0, tot_on.get(0).copied().unwrap_or(0) as i64) as i32;
        tail_pair.tail_len = a5_new;
        final_pairs[tail_tid] = Some(tail_pair);
        let interior_start = i_base.max(tail_full_end);
        let budget = (next_sb - interior_start).max(0);
        let (mut f_on, _, _) = allocate_interior_lengths_out_range_ex(
            &raw_on,
            &tot_on,
            &dif_on,
            &flags_on,
            budget as i32,
            1,
            2 * inc_n - 1,
            true,
            false,
        );
        rebalance_boundary_lengths(bank, &mut f_on, &recs_on);
        for ii in 0..inc_n {
            let mut pi = old_pairs[ii];
            if ii == 0 {
                pi.lead_len = lead_len_0;
            } else if 2 * ii < f_on.len() {
                pi.lead_len = f_on[2 * ii].max(0);
            }
            if ii + 1 < inc_n && 2 * ii + 1 < f_on.len() {
                pi.tail_len = f_on[2 * ii + 1].max(0);
            }
            final_pairs[tids[ii]] = Some(pi);
        }
    }
}

fn emit_phrase_events(
    bank: &DdiBank,
    notes: &[PlanNote],
    geoms: &[NoteGeom],
    phrase_start_notes: &[bool],
    final_pairs: &[Option<PairInfo>],
    final_pitches: &[Option<f32>],
    noise_sched: Option<&[u32]>,
) -> (Vec<EventSeg>, Vec<StaMeta>) {
    // Geometry pass, grouped into render phrases at real resets.
    let mut out: Vec<EventSeg> = Vec::new();
    let mut metas: Vec<StaMeta> = vec![StaMeta::default(); notes.len()];
    let mut sta_noise = StaNoise::new();
    let mut sta_noise_chunk: Option<u32> = None;
    let mut p0 = 0usize;
    while p0 < notes.len() {
        if geoms[p0].incoming.is_empty() && geoms[p0].tail.is_empty() {
            p0 += 1;
            continue;
        }
        let mut p1 = p0 + 1;
        while p1 < notes.len() && !phrase_start_notes[p1] {
            p1 += 1;
        }
        let nloc = p1 - p0;
        let zero_pair = PairInfo {
            lead_len: 0,
            tail_len: 0,
            lead_scale: 1.0,
            tail_scale: 1.0,
            special_lead: false,
            special_tail: false,
            args: [-1, -1, -1, -1],
        };
        let mut incoming: Vec<Vec<(Vec<String>, PairInfo, f32)>> = vec![Vec::new(); nloc];
        let mut tails: Vec<Vec<(Vec<String>, PairInfo, f32)>> = vec![Vec::new(); nloc];
        for local in 0..nloc {
            let ni = p0 + local;
            let ng = &geoms[ni];
            for (tid, key) in &ng.incoming {
                let pair = final_pairs.get(*tid).and_then(|v| *v).unwrap_or(zero_pair);
                let vp = final_pitches.get(*tid).and_then(|v| *v).unwrap_or(f32::NAN);
                incoming[local].push((key.clone(), pair, vp));
            }
            for (tid, key) in &ng.tail {
                let pair = final_pairs.get(*tid).and_then(|v| *v).unwrap_or(zero_pair);
                let vp = final_pitches.get(*tid).and_then(|v| *v).unwrap_or(f32::NAN);
                tails[local].push((key.clone(), pair, vp));
            }
        }

        if !incoming.is_empty() {
            let sb0 = notes[p0].sb as i64;
            clip_chain_at_zero(&mut incoming[0], sb0);
        }
        let mut evs: Vec<PhraseEvent> = Vec::new();
        let do_emit = |evs: &mut Vec<PhraseEvent>,
                       key: &[String],
                       mode: SegMode,
                       start: i64,
                       end: i64,
                       ni: usize,
                       split_len: i32,
                       lead_scale: f32,
                       tail_scale: f32,
                       special_lead: bool,
                       special_tail: bool,
                       args: [i32; 4],
                       var_pitch: f32| {
            if end > start {
                evs.push(PhraseEvent {
                    key: key.to_vec(),
                    mode,
                    start,
                    end,
                    note_idx: ni,
                    split_len,
                    lead_scale,
                    tail_scale,
                    special_lead,
                    special_tail,
                    args,
                    var_pitch,
                    sta_off: 0,
                });
            }
        };
        let mut in_start = vec![0i64; nloc];
        let mut in_end = vec![0i64; nloc];
        for local in 0..nloc {
            let ni = p0 + local;
            let note = &notes[ni];
            let sb = note.sb as i64;
            let inc = &incoming[local];
            if inc.is_empty() {
                in_start[local] = sb;
                in_end[local] = sb;
                continue;
            }
            let last = &inc[inc.len() - 1];
            let la4 = last.1.lead_len;
            let la5 = last.1.tail_len;
            let last_start = sb - la4 as i64;
            let last_end = sb + la5 as i64;
            let mode_last = SegMode::LeadCv;
            let mut prev_start = last_start;
            for (k, (key, pair, vp)) in inc.iter().enumerate().rev() {
                let lead_len = pair.lead_len;
                let tail_len = pair.tail_len;
                if k == inc.len() - 1 {
                    let start = sb - lead_len as i64;
                    let end = sb + tail_len as i64;
                    let mode = if key.len() == 2 && key[1] == "Sil" {
                        SegMode::Tail
                    } else {
                        mode_last
                    };
                    do_emit(
                        &mut evs,
                        key,
                        mode,
                        start,
                        end,
                        ni,
                        lead_len,
                        pair.lead_scale,
                        pair.tail_scale,
                        pair.special_lead,
                        pair.special_tail,
                        pair.args,
                        *vp,
                    );
                    prev_start = start;
                } else {
                    let end = prev_start;
                    let start = end - (lead_len + tail_len) as i64;
                    let mode = if key[0] == "Sil" {
                        SegMode::LeadVowel
                    } else {
                        SegMode::LeadCv
                    };
                    do_emit(
                        &mut evs,
                        key,
                        mode,
                        start,
                        end,
                        ni,
                        lead_len,
                        pair.lead_scale,
                        pair.tail_scale,
                        pair.special_lead,
                        pair.special_tail,
                        pair.args,
                        *vp,
                    );
                    prev_start = start;
                }
            }
            in_start[local] = prev_start;
            in_end[local] = last_end;
        }
        for local in 0..nloc {
            let ni = p0 + local;
            let note = &notes[ni];
            // The plan is built per 2048-block process chunk; the noise
            // counter restarts at each chunk boundary.
            let cid = note.sb / 2048;
            if sta_noise_chunk != Some(cid) {
                sta_noise_chunk = Some(cid);
                sta_noise = StaNoise::new();
            }
            let eb = note.eb as i64;
            let sta_start = in_end[local];
            let mut tail_layout: Vec<(Vec<String>, i64, i64, PairInfo, f32)> = Vec::new();
            let sta_end = if local + 1 < nloc {
                // Non-final note in a legato phrase: emit intermediate tail
                // transitions (everything except the final ->Sil) ending at
                // the start of the next note's incoming chain.
                let chain = &tails[local];
                let next_in = in_start[local + 1];
                if chain.len() >= 2 {
                    let inter = &chain[..chain.len() - 1];
                    let mut segs_rev: Vec<(Vec<String>, i64, i64, PairInfo, f32)> =
                        Vec::with_capacity(inter.len());
                    let mut next_start = next_in;
                    for idx in (0..inter.len()).rev() {
                        let (key, pair, vp) = &inter[idx];
                        let s = next_start - (pair.lead_len + pair.tail_len) as i64;
                        segs_rev.push((key.clone(), s, next_start, *pair, *vp));
                        next_start = s;
                    }
                    segs_rev.reverse();
                    let ts = segs_rev.first().map(|x| x.1).unwrap_or(next_in);
                    tail_layout = segs_rev;
                    ts
                } else {
                    next_in
                }
            } else if !tails[local].is_empty() {
                let chain = &tails[local];
                let mut segs_rev: Vec<(Vec<String>, i64, i64, PairInfo, f32)> =
                    Vec::with_capacity(chain.len());
                let mut next_start = eb;
                for idx in (0..chain.len()).rev() {
                    let (key, pair, vp) = &chain[idx];
                    let (s, e) = if idx + 1 == chain.len() {
                        (eb - pair.lead_len as i64, eb + pair.tail_len as i64)
                    } else {
                        (
                            next_start - (pair.lead_len + pair.tail_len) as i64,
                            next_start,
                        )
                    };
                    next_start = s;
                    segs_rev.push((key.clone(), s, e, *pair, *vp));
                }
                segs_rev.reverse();
                let ts = segs_rev.first().map(|x| x.1).unwrap_or(eb);
                tail_layout = segs_rev;
                ts
            } else {
                eb
            };
            let steady = geoms[ni]
                .steady_ph
                .clone()
                .or_else(|| note.rows.last().cloned())
                .unwrap_or_else(|| "a".to_string());
            let skey = vec![steady];
            let tab = find_table(bank, &skey);
            let cnt = tab
                .as_ref()
                .and_then(|t| pick_nearest(t, note.target))
                .map(|v| v.offsets.len() as u32)
                .unwrap_or(0)
                .max(1);
            let tail_a4 = tails[local]
                .last()
                .map(|x| x.1.lead_len as i64)
                .unwrap_or(0);
            let prov_len = (eb - tail_a4) - sta_start;
            let final_len = sta_end - sta_start;
            metas[ni] = StaMeta {
                prov_len,
                final_len,
                cnt,
                sta_start: sta_start.max(0) as u32,
            };
            if sta_end > sta_start && final_len >= MIN_STA as i64 {
                if let Some(tab) = tab {
                    let cnt = pick_nearest(tab, note.target)
                        .map(|v| v.offsets.len() as u32)
                        .unwrap_or(0)
                        .max(1);
                    let len = final_len as u32;
                    let chunks = if let Some(sched) = noise_sched {
                        let mut nz = StaNoise {
                            idx: sched.get(ni).copied().unwrap_or(0),
                        };
                        sta_chunks(len, cnt, &mut nz)
                    } else {
                        sta_chunks(len, cnt, &mut sta_noise)
                    };
                    let mut cur = sta_start;
                    for (c, off) in chunks {
                        let e = cur + c as i64;
                        do_emit(
                            &mut evs,
                            &skey,
                            SegMode::Sta,
                            cur,
                            e,
                            ni,
                            0,
                            1.0,
                            1.0,
                            false,
                            false,
                            [-1, -1, -1, -1],
                            f32::NAN,
                        );
                        if let Some(pe) = evs.last_mut() {
                            pe.sta_off = off;
                        }
                        cur = e;
                    }
                }
            }
            if !tail_layout.is_empty() {
                let next_phrase = local + 1 >= nloc && p1 < notes.len();
                for (tkey, ts, te, tpair, tvp) in tail_layout {
                    // A new phrase resets the previous phrase's tail,
                    // recreating it with default pair values.
                    let (ef8, ef9, eb22, eb23, eargs) = if next_phrase {
                        (1.0f32, 1.0f32, false, false, [-1, -1, -1, -1])
                    } else {
                        (
                            tpair.lead_scale,
                            tpair.tail_scale,
                            tpair.special_lead,
                            tpair.special_tail,
                            tpair.args,
                        )
                    };
                    let mode = if tkey.len() == 2 && tkey[1] == "Sil" {
                        SegMode::Tail
                    } else {
                        SegMode::LeadCv
                    };
                    do_emit(
                        &mut evs,
                        &tkey,
                        mode,
                        ts,
                        te,
                        ni,
                        tpair.lead_len,
                        ef8,
                        ef9,
                        eb22,
                        eb23,
                        eargs,
                        tvp,
                    );
                }
            }
            let _ = eb;
        }
        evs.sort_by_key(|e| (e.start.max(0), e.end));
        {
            let mut i0 = 0usize;
            while i0 < evs.len() {
                if evs[i0].mode == SegMode::Sta {
                    i0 += 1;
                    continue;
                }
                let mut j0 = i0 + 1;
                while j0 < evs.len()
                    && evs[j0].mode != SegMode::Sta
                    && evs[j0].start <= evs[j0 - 1].end + GAP_BRIDGE as i64
                {
                    j0 += 1;
                }
                if j0 - i0 >= 2 {
                    let first_start = evs[i0].start;
                    let last_end = evs[j0 - 1].end;
                    let mut bounds = Vec::with_capacity(j0 - i0 - 1);
                    for k in i0..j0 - 1 {
                        let s2b = evs[k].end + evs[k + 1].start;
                        let b = s2b.div_euclid(2);
                        bounds.push(b);
                    }
                    evs[i0].start = first_start;
                    for k in i0..j0 - 1 {
                        let b =
                            bounds[k - i0].clamp(evs[k].start, evs[k].end.max(evs[k].start + 1));
                        evs[k].end = b;
                        evs[k + 1].start = b;
                    }
                    evs[j0 - 1].end = last_end;
                }
                i0 = j0;
            }
        }
        for e in evs {
            let note = &notes[e.note_idx];
            let start = e.start.max(0) as u32;
            let end = e.end.max(0) as u32;
            if end <= start {
                continue;
            }
            emit_seg(
                bank,
                &mut out,
                e.key,
                e.mode,
                start,
                end,
                note,
                e.split_len,
                e.lead_scale,
                e.tail_scale,
                e.special_lead,
                e.special_tail,
                e.args,
                e.var_pitch,
                e.sta_off,
            );
        }
        p0 = p1;
    }
    out.sort_by_key(|e| e.start_blk);
    (out, metas)
}
pub(crate) fn build_native_events_inner(
    bank: &DdiBank,
    notes: &[PlanNote],
    noise_sched: Option<&[u32]>,
) -> (Vec<EventSeg>, Vec<StaMeta>) {
    let short_trig = short_gap_triggers(bank, notes);
    let mut state = PlannerState::default();
    for (k, note) in notes.iter().enumerate() {
        plan_single_note(bank, notes, k, note, &short_trig, &mut state);
    }
    let PlannerState {
        mut final_pairs,
        final_pitches,
        geoms,
        phrase_start_notes,
        ..
    } = state;

    compress_short_gaps(bank, notes, &geoms, &phrase_start_notes, &mut final_pairs);
    emit_phrase_events(
        bank,
        notes,
        &geoms,
        &phrase_start_notes,
        &final_pairs,
        &final_pitches,
        noise_sched,
    )
}

pub fn make_plan_note(
    sb: u32,
    eb: u32,
    midi: u8,
    velocity: u8,
    target: f32,
    rows: Vec<String>,
) -> PlanNote {
    let gain = 1.0f32;
    PlanNote {
        sb,
        eb,
        midi,
        velocity,
        target,
        rows,
        gain,
        force_reset: false,
        style: crate::render::style::DseStyle::legacy(),
    }
}
