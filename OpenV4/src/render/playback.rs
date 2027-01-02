//! Per-block frame preparation, channel blending, and playback input cache.

use super::events::find_table;
use super::phonemes::*;
use super::*;

pub(crate) fn rd_i16(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}

pub(crate) struct Caches {
    pub(crate) ddb_path: String,
    pub(crate) ddb: File,
    pub(crate) frames: HashMap<u64, Arc<RawFrame>>,
    pub(crate) pcm: HashMap<(u64, u32), Arc<(Vec<f32>, Vec<f32>)>>,
    pub(crate) nonempty: HashMap<u64, bool>,
    pub(crate) series1: HashMap<u64, Option<usize>>,
    pub(crate) thresholds: HashMap<(u64, [i32; 8]), [f32; 2]>,
    pub(crate) win: Vec<f32>,
}

impl Caches {
    pub(crate) fn new_with_ddb(ddb_path: &str) -> Self {
        Self::try_new_with_ddb(ddb_path).unwrap_or_else(|e| panic!("open ddb {ddb_path}: {e}"))
    }

    pub(crate) fn try_new_with_ddb(ddb_path: &str) -> Result<Self, String> {
        let ddb = File::open(ddb_path).map_err(|e| format!("open ddb {ddb_path}: {e}"))?;
        Ok(Self {
            ddb_path: ddb_path.to_string(),
            ddb,
            frames: HashMap::new(),
            pcm: HashMap::new(),
            nonempty: HashMap::new(),
            series1: HashMap::new(),
            thresholds: HashMap::new(),
            win: analysis_window_2048(),
        })
    }
    /// Per-segment cumulative PCM power thresholds, in dB, derived from
    /// the element's frame alignment table.
    pub(crate) fn variant_thresholds(&mut self, v: &DdiVariant) -> [f32; 2] {
        let key = (v.pcm_base, v.frame_align);
        if let Some(t) = self.thresholds.get(&key) {
            return *t;
        }
        let mut acc = 0.0f64;
        let mut count = 0.0f64;
        let mut out = [0.0f32; 2];
        let mut raw = vec![0u8; 512];
        for h in 0..2usize {
            let start = v.frame_align[h * 4];
            let end = v.frame_align[h * 4 + 1];
            let mut idx = start;
            while idx < end {
                let off = (v.pcm_base as i64 + (idx - start) as i64 * 256).max(0) as u64;
                let _ = self.ddb.seek(SeekFrom::Start(off));
                let _ = self.ddb.read_exact(&mut raw);
                let mut sum = 0.0f64;
                for i in 0..256usize {
                    let sv = i16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]);
                    let val = (sv as f32) * (1.0f32 / 32768.0f32);
                    let q = val * val;
                    sum += f64::from(q);
                }
                let p = sum / 256.0f64;
                acc += p * p;
                count += 1.0;
                idx += 1;
            }
            let ratio = if count > 0.0 {
                (acc / count) as f32
            } else {
                0.0
            };
            let log10 = (f64::from(ratio)).log10() as f32;
            out[h] = log10 * 10.0f32;
        }
        self.thresholds.insert(key, out);
        out
    }
    pub(crate) fn frame(&mut self, off: u64) -> Arc<RawFrame> {
        if let Some(v) = self.frames.get(&off) {
            return v.clone();
        }
        if self.frames.len() > 4096 {
            self.frames.clear();
        }
        let f = Arc::new(
            try_load_raw_frame(&self.ddb_path, off)
                .unwrap_or_else(crate::dse::channel::silent_raw_frame),
        );
        self.frames.insert(off, f.clone());
        f
    }
    pub(crate) fn try_frame(&mut self, off: u64) -> Option<Arc<RawFrame>> {
        if let Some(v) = self.frames.get(&off) {
            return Some(v.clone());
        }
        if self.frames.len() > 4096 {
            self.frames.clear();
        }
        let f = try_load_raw_frame(&self.ddb_path, off)?;
        let rc = Arc::new(f);
        self.frames.insert(off, rc.clone());
        Some(rc)
    }
    pub(crate) fn prepared(&mut self, base: u64, idx: u32) -> Arc<(Vec<f32>, Vec<f32>)> {
        let key = (base, idx);
        if let Some(v) = self.pcm.get(&key) {
            return v.clone();
        }
        if self.pcm.len() > 4096 {
            self.pcm.clear();
        }
        let off = base as i64 + 2 * (idx as i64 * 256 - 1024);
        let mut raw = vec![0u8; 4096];
        if off >= 0 {
            self.ddb.seek(SeekFrom::Start(off as u64)).ok();
            let _ = self.ddb.read_exact(&mut raw);
        }
        let pcm: Vec<i16> = (0..2048).map(|i| rd_i16(&raw, 2 * i)).collect();
        let p = prepare_source_frame(&pcm, &self.win);
        let v = Arc::new((p.re, p.im));
        self.pcm.insert(key, v.clone());
        v
    }
    pub(crate) fn pcm_power_at(&mut self, base: u64, coord: f32) -> f32 {
        let off = base as i64 + 2 * (((coord * 256.0f32) + 0.5f32).floor() as i64 - 1024);
        if off < 0 {
            return 0.0;
        }
        let mut raw = vec![0u8; 2049 * 2];
        self.ddb.seek(SeekFrom::Start(off as u64)).ok();
        if self.ddb.read_exact(&mut raw).is_err() {
            return 0.0;
        }
        let mut sum = 0.0f32;
        for i in 0..2049usize {
            let s = i16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]);
            let v = (s as f32) / 32768.0f32;
            sum += v * v;
        }
        sum / 2049.0f32
    }
    pub(crate) fn nonempty_range(&mut self, offsets: &[u64]) -> Option<(usize, usize)> {
        if offsets.is_empty() {
            return None;
        }
        let mut a = 0usize;
        while a < offsets.len() && !self.is_nonempty(offsets[a]) {
            a += 1;
        }
        if a >= offsets.len() {
            return None;
        }
        let mut b = offsets.len() - 1;
        while b > a && !self.is_nonempty(offsets[b]) {
            b -= 1;
        }
        Some((a, b))
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn frame_for_mode(
        &mut self,
        offsets: &[u64],
        local: usize,
        seg_len: usize,
        mode: SegMode,
        is_vv: bool,
        vowel_split_len: usize,
        fa: [i32; 8],
        split_len: usize,
        sta_off: u32,
    ) -> Option<(u64, usize, usize)> {
        let (a, b) = self.nonempty_range(offsets)?;
        let span = b - a;
        let den = seg_len.saturating_sub(1).max(1);
        let pos = |start: usize, sp: usize| -> usize {
            if seg_len <= 1 {
                start
            } else {
                start + (local * sp + den / 2) / den
            }
        };
        let pos_full = pos;
        // Context frames come from the non-empty range, scaled to the segment.
        let raw_idx = if mode == SegMode::Sta {
            (a + sta_off as usize + local).min(b)
        } else {
            match mode {
                SegMode::Sta | SegMode::LeadCv | SegMode::LeadVowel => pos(a, span),
                SegMode::Tail => {
                    let mid = a + (span + 1) / 2;
                    pos(mid, b.saturating_sub(mid))
                }
            }
        }
        .min(b);
        // PCM source index spans the full offsets array (including leading
        // empty positions, whose PCM contains unvoiced consonant noise),
        // scaled over the segment duration.
        let olen = offsets.len().saturating_sub(1);
        // Vowel-to-vowel ART frame playback starts at `series1_len - t8` and
        // advances 1:1 for both context and PCM indices, where `t8` is the
        // target note start minus the event start.
        if is_vv && vowel_split_len > 0 && mode == SegMode::LeadCv {
            if let Some(s1) = self.series1_len(offsets) {
                let st = s1.saturating_sub(vowel_split_len);
                let ridx = (a + st + local).min(b);
                return Some((offsets[ridx], ridx, ridx.min(olen)));
            }
        }
        // ART transition PCM frame selection uses the two `frame_align`
        // ranges: positions before the split use the first range, and later
        // positions use the second range, scaled within each group.
        let pcm_idx = if matches!(mode, SegMode::LeadCv | SegMode::LeadVowel | SegMode::Tail)
            && split_len > 0
            && split_len < seg_len
        {
            let (gs, ge, loc, _lpart) = if local < split_len {
                (fa[0], fa[1], local, split_len)
            } else {
                (fa[4], fa[5], local - split_len, seg_len - split_len)
            };
            let gs = gs.max(0) as usize;
            let ge = (ge.max(0) as usize).min(offsets.len());
            if ge <= gs {
                gs.min(olen)
            } else if local >= split_len {
                (gs + loc).min(ge - 1).min(olen)
            } else {
                // In the first part, index from the end of the lead range:
                // `fa1 - split_len + local`.
                let base = fa[1].max(0) as usize;
                let idx = base.saturating_sub(split_len) + loc;
                idx.max(gs).min(ge - 1).min(olen)
            }
        } else if mode == SegMode::Sta {
            (sta_off as usize + local).min(olen)
        } else {
            match mode {
                SegMode::Sta | SegMode::LeadCv | SegMode::LeadVowel => pos_full(0, olen),
                SegMode::Tail => raw_idx,
            }
        }
        .min(olen);
        let mut raw_idx = raw_idx;
        if matches!(mode, SegMode::LeadCv | SegMode::LeadVowel | SegMode::Tail)
            && split_len > 0
            && split_len < seg_len
        {
            let cand = pcm_idx;
            if cand < offsets.len() && self.is_nonempty(offsets[cand]) {
                raw_idx = cand;
            }
        }
        Some((offsets[raw_idx], raw_idx, pcm_idx))
    }
    pub(crate) fn series1_len(&mut self, offsets: &[u64]) -> Option<usize> {
        if offsets.is_empty() {
            return None;
        }
        let key = offsets[0];
        if let Some(v) = self.series1.get(&key) {
            return *v;
        }
        let mut prev = -1.0f64;
        let mut found = None;
        let mut hdr = [0u8; 32];
        for (i, &off) in offsets.iter().enumerate() {
            if self.ddb.seek(SeekFrom::Start(off)).is_err() {
                break;
            }
            if self.ddb.read_exact(&mut hdr).is_err() {
                break;
            }
            let ts = f64::from_le_bytes(hdr[12..20].try_into().unwrap());
            if i > 0 && ts + 1e-9 < prev {
                found = Some(i);
                break;
            }
            prev = ts;
        }
        self.series1.insert(key, found);
        found
    }
    pub(crate) fn is_nonempty(&mut self, off: u64) -> bool {
        if let Some(&v) = self.nonempty.get(&off) {
            return v;
        }
        let mut h = [0u8; 32];
        self.ddb.seek(SeekFrom::Start(off)).ok();
        let read_ok = self.ddb.read_exact(&mut h).is_ok();
        let size = u32::from_le_bytes(h[4..8].try_into().unwrap()) as usize;
        let ok = read_ok
            && &h[0..4] == b"FRM2"
            && size > 32
            && size <= 0x40000
            && &h[28..32] != b"ENV ";
        self.nonempty.insert(off, ok);
        ok
    }
}

pub(crate) struct BlockPrep {
    pub(crate) ctx: CtxData,
    pub(crate) raw: Arc<RawFrame>,
    pub(crate) fidx_sel: usize,
    pub(crate) vfsrc_pitch: f32,
    pub(crate) vfsrc_pitch2: f32,
    pub(crate) vfsrc_base_pitch: f32,
    pub(crate) ratio: f32,
    pub(crate) gate: bool,
    pub(crate) e12_pos: f32,
    pub(crate) ch_a_shift: f32,
}

pub(crate) fn clamp_i32_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// Parameters of the shared fricative transition curve.
pub(crate) struct FricCurve {
    pub(crate) s4: f32,
    s5: f32,
    p4: f32,
    r: f32,
    vr: f32,
    z1: f32,
    z2: f32,
}

pub(crate) fn make_fric_curve(c1: i32, c2: i32) -> FricCurve {
    let c1f = c1 as f32;
    let c2f = c2 as f32;
    let s4 = (c1f - 1.0) * 0.5;
    let s5 = (c1f * (c2f / c1f) - 1.0) * 0.5;
    let p4 = s4 * 0.25;
    let q = s5 - s4;
    let r = q / (s5 - p4);
    let vr = s4 * 0.75;
    let z1 = -(r / vr);
    let z2 = -((1.0 - r) / q);
    FricCurve {
        s4,
        s5,
        p4,
        r,
        vr,
        z1,
        z2,
    }
}

pub(crate) fn fric_curve_eval(t0: f32, c: &FricCurve, clamp_negative: bool) -> f32 {
    let mut t = t0;
    let mut wrapped = false;
    if t > c.s5 {
        let d = t - c.s5;
        t = c.s5 - d;
        wrapped = true;
    }
    if clamp_negative && t < 0.0 {
        t = 0.0;
    }
    if c.p4 < t {
        if t <= c.s4 {
            let d = t - c.p4;
            t = t + (c.z1 * 0.5) * (d * d);
        } else {
            let d = t - c.s4;
            let mut v = c.s4 - (c.vr * c.r) * 0.5;
            v += d * (1.0 - c.r);
            v += (c.z2 * 0.5) * (d * d);
            t = v;
        }
    }
    if wrapped {
        t = c.s4 - (t - c.s4);
    }
    t
}

#[derive(Clone, Copy)]
struct TransitionParams {
    lead_len: i32,
    tail_len: i32,
    lead_span: i32,
    tail_span: i32,
    lead_width: i32,
    tail_width: i32,
    lead_low: i32,
    lead_high: i32,
    tail_low: i32,
    tail_high: i32,
    lead_start: i32,
    tail_start: i32,
    lead_end: i32,
    tail_end: i32,
    fa0: i32,
    fa1: i32,
    fa4: i32,
    fa5: i32,
    fa6: i32,
    fa7: i32,
    s0: i32,
    s1: i32,
    tail_delta_f: f32,
    split_len: usize,
}
fn transition_params(
    seg_len: usize,
    split_len: usize,
    lead_scale: f32,
    tail_scale: f32,
    fa: [i32; 8],
) -> TransitionParams {
    let lead_len = split_len as i32;
    let tail_len = seg_len.saturating_sub(split_len) as i32;
    let fa0 = fa[0];
    let fa1 = fa[1];
    let fa2 = fa[2];
    let fa3 = fa[3];
    let fa4 = fa[4];
    let fa5 = fa[5];
    let fa6 = fa[6];
    let fa7 = fa[7];
    let low0 = fa0.max(fa2.min(fa3));
    let high0 = fa1.min(fa2.max(fa3));
    let low1 = fa4.max(fa6.min(fa7));
    let high1 = fa5.min(fa6.max(fa7));
    let d0 = high0 - low0;
    let span0 = fa1 - fa0;
    let d1 = high1 - low1;
    let span1 = fa5 - fa4;
    let mut w0 = round_scale_val(d0 as f32);
    let s0 = round_scale_val(span0 as f32);
    let s1 = round_scale_val(span1 as f32);
    let mut w1 = round_scale_val(d1 as f32);
    let mut low0 = low0;
    let mut high0 = high0;
    let mut low1 = low1;
    let mut high1 = high1;
    if w0 > s0 {
        w0 = s0;
        low0 = fa0;
        high0 = fa1;
    }
    if w1 > s1 {
        w1 = s1;
        low1 = fa4;
        high1 = fa5;
    }
    let mut lead_width = w0;
    let mut lead_span = s0;
    let mut lead_low = low0;
    let lead_high = high0;
    let tail_low = low1;
    let mut tail_high = high1;
    let mut tail_width = w1;
    let mut tail_span = s1;
    let mut tail_delta_f = d1 as f32;
    let mut lead_start = fa0;
    let tail_start = fa4;
    let tail_end_orig = fa5;
    let lead_end = fa1;
    let _ = high1;
    if lead_scale < 1.0 {
        let wf = (lead_width as f32 * lead_scale).max(1.0);
        let wp = round_scale_val(wf);
        lead_width = wp;
        lead_span = wp;
        lead_start = lead_high - wp;
        lead_low = lead_high - wp;
    }
    let mut tail_end = tail_end_orig;
    if tail_scale < 1.0 {
        let wf = (tail_width as f32 * tail_scale).max(1.0);
        let wp = round_scale_val(wf);
        tail_width = wp;
        tail_span = wp;
        tail_high = lead_high + wp;
        tail_end = lead_high + wp;
        tail_delta_f = wf;
    }
    TransitionParams {
        lead_len,
        tail_len,
        lead_span,
        tail_span,
        lead_width,
        tail_width,
        lead_low,
        lead_high,
        tail_low,
        tail_high,
        lead_start,
        tail_start,
        lead_end,
        tail_end,
        fa0,
        fa1,
        fa4,
        fa5,
        fa6,
        fa7,
        s0,
        s1,
        tail_delta_f,
        split_len,
    }
}

fn transition_lead_pos(
    bank: &DdiBank,
    caches: &mut Caches,
    pcm_base: u64,
    params: &TransitionParams,
    local: usize,
    s2: &str,
    special_lead: bool,
    args: [i32; 4],
) -> f32 {
    let i = local as f32;
    if special_lead && is_unvoiced_fricative(bank, s2) {
        // Unvoiced fricative lead curve built from the first and third arguments.
        let cv = make_fric_curve(args[0], args[2]);
        let idx = local as i32;
        let t = (idx + (args[2] - params.lead_len)) as f32;
        let cur = fric_curve_eval(t, &cv, true);
        let val = params.lead_start as f32 + (cur - (args[0] - params.lead_span) as f32);
        clamp_i32_f32(val, params.lead_start as f32, (params.lead_end - 1) as f32)
    } else if special_lead && is_nasal_liquid(bank, s2) {
        // Nasals and liquids: hold at the lead start, then ramp.
        let n1 = params.lead_len - params.lead_span;
        if (local as i32) < n1 {
            (params.lead_start.min(params.lead_high - 1)) as f32
        } else {
            let k = local as i32 - n1;
            clamp_i32_f32(
                (params.lead_start + k) as f32,
                params.lead_start as f32,
                (params.lead_high - 1) as f32,
            )
        }
    } else if special_lead && is_semivowel_voiced_fric(bank, s2) {
        // Semivowels and voiced fricatives: ramp, pausing at the quietest
        // frame found in the lead range.
        let lower = params.lead_start as f32;
        let upper = (params.lead_high - 1) as f32;
        let ii = local as i32;
        if params.lead_len <= params.lead_span {
            clamp_i32_f32(lower + ii as f32, lower, upper)
        } else {
            let mut min_p = 1.0f32;
            let mut m: Option<i32> = None;
            let mut idx = 0i32;
            let mut fr = params.fa0;
            while fr < params.fa1 {
                let pw = caches.pcm_power_at(pcm_base, fr as f32);
                if pw < min_p {
                    min_p = pw;
                    m = Some(idx);
                }
                fr += 1;
                idx += 1;
            }
            if let Some(m) = m {
                let new_x30 = params.lead_span - m - 1;
                let limit = params.lead_len - new_x30;
                if ii < m {
                    clamp_i32_f32(lower + ii as f32, lower, upper)
                } else if ii < limit {
                    clamp_i32_f32(lower + m as f32, lower, upper)
                } else {
                    let raw = params.lead_start + ii + params.lead_span - params.lead_len;
                    clamp_i32_f32(raw as f32, lower, upper)
                }
            } else {
                clamp_i32_f32(lower + ii as f32, lower, upper)
            }
        }
    } else if params.lead_len < params.lead_width {
        let wm = params.lead_width - params.lead_len;
        if is_unvoiced_plosive_affr(bank, s2) {
            let newhigh = ((params.lead_high as f32) - (wm as f32)).trunc() as i32;
            let lower = params.lead_low as f32;
            let upper = (newhigh - 1) as f32;
            let base = lower;
            clamp_i32_f32(base + i, lower, upper)
        } else {
            let basef = (params.lead_low as f32) + (wm as f32);
            let lower = basef.trunc();
            let upper = (params.lead_high - 1) as f32;
            clamp_i32_f32(basef + i, lower, upper)
        }
    } else if params.lead_len > params.lead_span {
        let step = if params.lead_len > 1 {
            let ratio = ((params.lead_len - 1) as f32) / ((params.lead_span - 1) as f32);
            if ratio == 0.0 { 0.0f32 } else { 1.0f32 / ratio }
        } else {
            0.0
        };
        let base = params.lead_start as f32;
        clamp_i32_f32(base + i * step, base, (params.lead_end - 1) as f32)
    } else {
        let base = (params.lead_end - params.lead_len) as f32;
        clamp_i32_f32(base + i, base, (params.lead_end - 1) as f32)
    }
}

fn transition_tail_pos(
    bank: &DdiBank,
    caches: &mut Caches,
    pcm_base: u64,
    params: &TransitionParams,
    local: usize,
    s3: &str,
    special_tail: bool,
    args: [i32; 4],
) -> f32 {
    let i = local.saturating_sub(params.split_len);
    if special_tail && params.tail_len > params.tail_span && is_unvoiced_fricative(bank, s3) {
        // Unvoiced fricative tail when the tail is longer than its span:
        // evaluate the second half of the curve.
        let cv = make_fric_curve(args[1], args[3]);
        let cur = fric_curve_eval(i as f32, &cv, false);
        let val = params.tail_start as f32 + cur;
        clamp_i32_f32(val, params.tail_low as f32, (params.tail_end - 1) as f32)
    } else if special_tail && is_plosive_affricate(bank, s3) {
        let g = params.s0.min(params.s1);
        let lower_scan = params.fa4 - g;
        let mut min_p = 1.0f32;
        let mut split = params.fa5 - 1;
        let mut scan_frame = params.fa5 - 1;
        while scan_frame >= lower_scan {
            let pw = caches.pcm_power_at(pcm_base, scan_frame as f32);
            if pw < min_p {
                min_p = pw;
                split = scan_frame - params.fa4;
            }
            scan_frame -= 1;
        }
        let lower = params.tail_low as f32;
        let upper = (params.tail_end - 1) as f32;
        let ii = i as i32;
        let gap_end = params.tail_len + split.max(0) - params.tail_span;
        if ii < split && ii < gap_end {
            clamp_i32_f32(lower + ii as f32, lower, upper)
        } else if ii < gap_end {
            FLT_MAX_NEG
        } else {
            let v = params.tail_low + ii - params.tail_len + params.tail_span;
            clamp_i32_f32(v as f32, lower, upper)
        }
    } else if special_tail && is_semivowel_voiced_fric(bank, s3) {
        let lower = params.tail_low as f32;
        let upper = (params.tail_end - 1) as f32;
        let ii = i as i32;
        if params.tail_len <= params.tail_span {
            clamp_i32_f32(lower + ii as f32, lower, upper)
        } else {
            let mut min_p = 1.0f32;
            let mut m: Option<i32> = None;
            let mut idx = 0i32;
            let mut fr = params.fa4;
            while fr < params.fa5 {
                let pw = caches.pcm_power_at(pcm_base, fr as f32);
                if pw < min_p {
                    min_p = pw;
                    m = Some(idx);
                }
                fr += 1;
                idx += 1;
            }
            if let Some(m) = m {
                let new_x5c = params.tail_span - m - 1;
                let limit = params.tail_len - new_x5c;
                if ii < m {
                    clamp_i32_f32(lower + ii as f32, lower, upper)
                } else if ii < limit {
                    clamp_i32_f32(lower + m as f32, lower, upper)
                } else {
                    let raw = params.tail_low + ii + params.tail_span - params.tail_len;
                    clamp_i32_f32(raw as f32, lower, upper)
                }
            } else {
                clamp_i32_f32(lower + ii as f32, lower, upper)
            }
        }
    } else if special_tail && is_nasal_liquid(bank, s3) {
        let lower = params.tail_low as f32;
        let upper = (params.tail_end - 1) as f32;
        let ii = i as i32;
        if ii < params.tail_span {
            clamp_i32_f32(lower + ii as f32, lower, upper)
        } else {
            upper.clamp(lower, upper.max(lower))
        }
    } else if params.tail_len < params.tail_width {
        let delta = params.tail_width - params.tail_len;
        let lower = params.tail_low as f32;
        let upper = (params.tail_high - delta - 1) as f32;
        let step = if params.tail_len > 1 { 1.0 } else { 0.0 };
        clamp_i32_f32(lower + i as f32 * step, lower, upper)
    } else if params.tail_len == params.tail_width {
        let td = params.fa7 - params.fa6;
        let lower = params.tail_low as f32;
        let upper = (params.tail_low + td - 1) as f32;
        let val = if i as i32 == params.tail_len - 1 {
            params.tail_delta_f - 1.0 + lower
        } else {
            lower + i as f32
        };
        clamp_i32_f32(val, lower, upper)
    } else if params.tail_len <= params.tail_span {
        let lower = params.tail_low as f32;
        let upper = (params.tail_low + params.tail_len - 1) as f32;
        clamp_i32_f32(lower + i as f32, lower, upper)
    } else {
        let step = if params.tail_len > 1 {
            let ratio = ((params.tail_len - 1) as f32) / ((params.tail_span - 1) as f32);
            if ratio == 0.0 { 0.0f32 } else { 1.0f32 / ratio }
        } else {
            0.0
        };
        let base = params.tail_start as f32;
        clamp_i32_f32(base + i as f32 * step, base, (params.tail_end - 1) as f32)
    }
}

pub(crate) fn e12_pos_transition(
    bank: &DdiBank,
    caches: &mut Caches,
    pcm_base: u64,
    local: usize,
    seg_len: usize,
    split_len: usize,
    lead_scale: f32,
    tail_scale: f32,
    fa: [i32; 8],
    s2: &str,
    s3: &str,
    special_lead: bool,
    special_tail: bool,
    args: [i32; 4],
) -> f32 {
    let params = transition_params(seg_len, split_len, lead_scale, tail_scale, fa);
    if local < split_len {
        transition_lead_pos(
            bank,
            caches,
            pcm_base,
            &params,
            local,
            s2,
            special_lead,
            args,
        )
    } else {
        transition_tail_pos(
            bank,
            caches,
            pcm_base,
            &params,
            local,
            s3,
            special_tail,
            args,
        )
    }
}

pub(crate) fn map_interp_q(sfa: [i32; 8], ffsrc: [i32; 8], p: f32) -> (f32, usize) {
    let mut h = 0usize;
    for hh in 0..2usize {
        let st = ffsrc[hh * 4] as f32;
        let en = ffsrc[hh * 4 + 1] as f32;
        if p >= st && p < en {
            h = hh;
            break;
        }
    }
    let a0 = ffsrc[h * 4] as f32;
    let a1 = ffsrc[h * 4 + 1] as f32;
    let a2 = ffsrc[h * 4 + 2] as f32;
    let a3 = ffsrc[h * 4 + 3] as f32;
    let b0 = sfa[h * 4] as f32;
    let b1 = sfa[h * 4 + 1] as f32;
    let b2 = sfa[h * 4 + 2] as f32;
    let b3 = sfa[h * 4 + 3] as f32;
    let a3m1 = a3 - 1.0;
    let a1m1 = a1 - 1.0;
    let b3m1 = b3 - 1.0;
    let b1m1 = b1 - 1.0;
    let q = if p < a2 {
        if (a2 - a0).abs() > 1e-6 {
            b0 + (p - a0) * (b2 - b0) / (a2 - a0)
        } else {
            b0
        }
    } else if p <= a3m1 {
        if (a3m1 - a2).abs() > 1e-6 {
            b2 + (p - a2) * (b3m1 - b2) / (a3m1 - a2)
        } else {
            b2
        }
    } else if (a1m1 - a3m1).abs() > 1e-6 {
        b3m1 + (p - a3m1) * (b1m1 - b3m1) / (a1m1 - a3m1)
    } else {
        b3m1
    };
    (q.max(0.0), h)
}

pub(crate) fn selected_interp_ctx_q(
    caches: &mut Caches,
    interp: &DdiVariant,
    ffsrc: [i32; 8],
    p: f32,
) -> Option<(CtxData, f32, usize)> {
    let (q, h) = map_interp_q(interp.frame_align, ffsrc, p);
    let qf = q.floor() as usize;
    let qc = qf + 1;
    let qfr = q - qf as f32;
    let maxi = interp.offsets.len().saturating_sub(1);
    let f0 = caches.try_frame(interp.offsets[qf.min(maxi)])?;
    if qfr > 1e-6 {
        if let Some(f1) = caches.try_frame(interp.offsets[qc.min(maxi)]) {
            return Some((blend_full(&f0.ctx, &f1.ctx, qfr), q, h));
        }
    }
    Some((f0.ctx.clone(), q, h))
}

/// Choose the interpolation element closest to the target pitch.
/// Candidates must lie strictly beyond the 100-cent threshold on the
/// target side of `fsrc`, ranked by
/// `|Δduration|/0.3*0.25 + |Δpitch|/100 + |Δsrc_span|/src_span*0.25`.
pub(crate) fn select_interp_variant<'a>(
    table: &'a [DdiVariant],
    fsrc: &DdiVariant,
    target: f32,
) -> Option<&'a DdiVariant> {
    let dir_down = fsrc.pitch > target;
    let span_sum = |v: &DdiVariant| -> i32 {
        (v.frame_align[3] - v.frame_align[2]) + (v.frame_align[7] - v.frame_align[6])
    };
    let fs_span = span_sum(fsrc);
    let mut best: Option<&DdiVariant> = None;
    let mut best_score = -1.0f32;
    for u in table {
        if std::ptr::eq(u, fsrc) {
            continue;
        }
        let ok = if dir_down {
            u.pitch < fsrc.pitch - 100.0
        } else {
            u.pitch > fsrc.pitch + 100.0
        };
        if !ok {
            continue;
        }
        let d_dur = (f32::from_bits((fsrc.duration as f32).to_bits()) - u.duration as f32).abs();
        let t_dur = (d_dur / 0.3f32) * 0.25f32;
        let d_pitch = (fsrc.pitch - u.pitch).abs();
        let t_pitch = d_pitch / 100.0f32;
        let mut score = t_dur + t_pitch;
        let us = span_sum(u);
        if fs_span > 0 {
            score += ((fs_span - us).abs() as f32 / fs_span as f32) * 0.25f32;
        }
        if best.is_none() || best_score > score {
            best = Some(u);
            best_score = score;
        }
    }
    best
}

pub(crate) fn interp_ratio_ok(fs: &DdiVariant, sel: &DdiVariant, h: usize) -> bool {
    let fa = &fs.frame_align;
    let sa = &sel.frame_align;
    let count = if fa[4..8].iter().all(|&x| x == 0) {
        1
    } else {
        2
    };
    if count < 2 {
        return true;
    }
    let hh = h.min(count - 1);
    let fl = (fa[hh * 4 + 1] - fa[hh * 4]) as f32;
    let cl = (sa[hh * 4 + 1] - sa[hh * 4]) as f32;
    if cl <= 0.0 {
        return false;
    }
    let ratio = fl / cl;
    let lo = f32::from_bits(0x3eaa_aaab);
    !(ratio < lo || ratio > 3.0f32)
}

pub(crate) fn fsrc_variant<'a>(
    table: &'a [DdiVariant],
    ev: &EventSeg,
    pitch: f32,
) -> Option<&'a DdiVariant> {
    if ev.var_pitch.is_finite() {
        let mut found = None;
        let mut best = f32::INFINITY;
        for v in table {
            let d = (v.pitch - ev.var_pitch).abs();
            if d < best {
                best = d;
                found = Some(v);
            }
        }
        if best < 0.05 {
            return found;
        }
    }
    if ev.seg.key.len() >= 2 {
        let st = if art_uses_pblk(ev.seg.mode) {
            pitch
        } else {
            ev.target
        };
        return pick_nearest(table, st);
    }
    pick_nearest(table, ev.target)
}

pub(crate) fn channel_weight(
    caches: &mut Caches,
    vfsrc: &DdiVariant,
    interp: &DdiVariant,
    target: f32,
    is_sta: bool,
    p: f32,
    q: f32,
    h: usize,
    xstate: &mut f32,
    template_mode: bool,
) -> (f32, f32, f32) {
    if !(vfsrc.pitch > -3.0e38f32) || !(interp.pitch > -3.0e38f32) {
        if !template_mode && !is_sta {
            *xstate = 0.0f32;
        }
        return (0.0f32, 0.0f32, 0.0f32);
    }
    let denom = interp.pitch - vfsrc.pitch;
    let mut w = if denom != 0.0 {
        (target - vfsrc.pitch) / denom
    } else {
        0.0
    };
    if w < 0.0 {
        w = 0.0;
    } else if w > 1.0 {
        w = 1.0;
    }
    if is_sta {
        if !template_mode {
            *xstate = 0.0f32;
        }
        return (w, 0.0, 0.0);
    }
    let w_ch = w;
    let th_fs = caches.variant_thresholds(vfsrc);
    let th_sel = caches.variant_thresholds(interp);
    let pf = caches.pcm_power_at(vfsrc.pcm_base, p);
    let ps = caches.pcm_power_at(interp.pcm_base, q);
    let db_of = |pw: f32| -> f32 {
        let sq = pw * pw;
        if 1.0e-20f32 <= sq {
            (f64::from(sq).log10() as f32) * 10.0f32
        } else {
            -200.0f32
        }
    };
    let db1 = db_of(pf);
    let db2 = db_of(ps);
    let def1 = (db1 - th_fs[h.min(1)]).min(0.0f32);
    let def2 = (db2 - th_sel[h.min(1)]).min(0.0f32);
    let diff = (def1 - def2).abs();
    let mut x = (diff - 6.0f32) / 6.0f32;
    if x < 0.0 {
        x = 0.0;
    } else if x > 1.0 {
        x = 1.0;
    }
    // Global rate limiter: limit each update step to 0.3; the state is shared
    // across the session and reset for each chunk render.
    if !template_mode {
        let prev = *xstate;
        let d = x - prev;
        let ratio = d.abs() / 0.3f32;
        let xs = if ratio > 1.0f32 {
            prev + d / ratio
        } else {
            prev + d
        };
        *xstate = xs;
        x = xs;
    }
    if x > 0.0 {
        let dec = x * w;
        w -= dec;
    }
    let w_final = w;
    // Level delta in dB of mean powers P (not P^2), floored at -200 and
    // blended at the current and final crossfade weights; keep only decreases.
    let db_p = |pw: f32| -> f32 {
        if 1.0e-20f32 <= pw {
            (f64::from(pw).log10() as f32) * 10.0f32
        } else {
            -200.0f32
        }
    };
    let db_fs = db_p(pf);
    let db_sel = db_p(ps);
    let a = ((1.0f32 - w_ch) * db_fs) + (db_sel * w_ch);
    let b = ((1.0f32 - w_final) * db_fs) + (db_sel * w_final);
    let delta = if b >= a { a - b } else { 0.0f32 };
    // When the selected context is empty, compensate the level by adding
    // `min(10*log10(ps/pf) * w_final, 20.0)`.
    let mut term = 0.0f32;
    if pf > 0.0 && ps > 0.0 {
        let ratio = ps / pf;
        let lg = (ratio as f64).log10() as f32;
        term = lg * (w_final * 10.0f32);
        if term > 20.0f32 {
            term = 20.0f32;
        }
    }
    (w_final, delta, term)
}

struct PrepBranchOutput {
    raw: Arc<RawFrame>,
    ctx: CtxData,
    fidx_sel: usize,
    ch_b: Option<Arc<RawFrame>>,
    blend_fraction: f32,
    e12_pos: f32,
    ch_a_shift: f32,
    sel_empty: bool,
    mixed_frac_blend: bool,
}

#[allow(unused_assignments)]
fn prep_exact_transition(
    bank: &DdiBank,
    caches: &mut Caches,
    vfsrc: &DdiVariant,
    interp: &DdiVariant,
    ev: &EventSeg,
    pitch: f32,
    local: usize,
    seg_len: usize,
    xstate: &mut f32,
    template_mode: bool,
    fallback_raw: &Arc<RawFrame>,
) -> Option<PrepBranchOutput> {
    let mut sel_empty = false;
    let mut mixed_frac_blend = false;
    let mut e12_pos = f32::NAN;
    let mut ch_a_shift = 0.0f32;

    let pos = e12_pos_transition(
        bank,
        caches,
        vfsrc.pcm_base,
        local,
        seg_len,
        ev.split_len as usize,
        ev.lead_scale,
        ev.tail_scale,
        vfsrc.frame_align,
        &ev.seg.key[0],
        &ev.seg.key[1],
        ev.special_lead,
        ev.special_tail,
        ev.args,
    );
    if pos < 0.0 {
        return None;
    }
    e12_pos = pos;
    let maxidx = vfsrc.offsets.len().saturating_sub(1);
    let n0f = pos.floor();
    let n0 = if n0f < 0.0 {
        0usize
    } else {
        (n0f as usize).min(maxidx)
    };
    let frac = (pos - n0f).clamp(0.0, 1.0);
    let n1 = (n0 + 1).min(maxidx);
    let raw0 = match caches.try_frame(vfsrc.offsets[n0]) {
        Some(r) => r,
        None => {
            sel_empty = true;
            fallback_raw.clone()
        }
    };
    let (_q0m, h0m) = map_interp_q(interp.frame_align, vfsrc.frame_align, n0 as f32);
    let ratio_ok0 = interp_ratio_ok(vfsrc, interp, h0m);
    let (interp0, q0, h0, valid0) = if ratio_ok0 {
        match selected_interp_ctx_q(caches, interp, vfsrc.frame_align, n0 as f32) {
            Some(x) => (x.0, x.1, x.2, true),
            None => {
                let (q, h) = map_interp_q(interp.frame_align, vfsrc.frame_align, n0 as f32);
                (raw0.ctx.clone(), q, h, false)
            }
        }
    } else {
        (raw0.ctx.clone(), _q0m, h0m, false)
    };
    let (w0, d0, t0) = if ratio_ok0 {
        channel_weight(
            caches,
            vfsrc,
            interp,
            pitch,
            false,
            n0 as f32,
            q0,
            h0,
            xstate,
            template_mode,
        )
    } else {
        if !template_mode {
            *xstate = 0.0f32;
        }
        (0.0f32, 0.0f32, 0.0f32)
    };
    let mut slot0 = if ratio_ok0 && valid0 {
        blend_channel_partial(&raw0.ctx, &interp0, w0)
    } else {
        raw0.ctx.clone()
    };
    if ratio_ok0 {
        slot0.e8 += d0 + if valid0 { 0.0 } else { t0 };
    }
    let shift0 = if ratio_ok0 { d0 + t0 } else { 0.0 };
    ch_a_shift = shift0;
    let mut ch_b: Option<Arc<RawFrame>> = None;
    let mut blend_fraction = 0.0f32;
    let (mixed, raw_chosen, chosen_idx) = if frac > 1e-8 && n1 != n0 {
        let raw1 = match caches.try_frame(vfsrc.offsets[n1]) {
            Some(r) => r,
            None => {
                sel_empty = true;
                fallback_raw.clone()
            }
        };
        let (_q1m, h1m) = map_interp_q(interp.frame_align, vfsrc.frame_align, n1 as f32);
        let ratio_ok1 = interp_ratio_ok(vfsrc, interp, h1m);
        let (interp1, q1, h1, valid1) = if ratio_ok1 {
            match selected_interp_ctx_q(caches, interp, vfsrc.frame_align, n1 as f32) {
                Some(x) => (x.0, x.1, x.2, true),
                None => {
                    let (q, h) = map_interp_q(interp.frame_align, vfsrc.frame_align, n1 as f32);
                    (raw1.ctx.clone(), q, h, false)
                }
            }
        } else {
            (raw1.ctx.clone(), _q1m, h1m, false)
        };
        let (w1, d1, t1) = if ratio_ok1 {
            channel_weight(
                caches,
                vfsrc,
                interp,
                pitch,
                false,
                n1 as f32,
                q1,
                h1,
                xstate,
                template_mode,
            )
        } else {
            if !template_mode {
                *xstate = 0.0f32;
            }
            (0.0f32, 0.0f32, 0.0f32)
        };
        let mut slot1 = if ratio_ok1 && valid1 {
            blend_channel_partial(&raw1.ctx, &interp1, w1)
        } else {
            raw1.ctx.clone()
        };
        if ratio_ok1 {
            slot1.e8 += d1 + if valid1 { 0.0 } else { t1 };
        }
        let shift1 = if ratio_ok1 { d1 + t1 } else { 0.0 };
        let m = blend_context_weighted(&slot0, &slot1, frac);
        mixed_frac_blend = true;
        if frac > 0.5 {
            ch_b = Some(raw0.clone());
            blend_fraction = 1.0 - frac;
            ch_a_shift = shift1;
            (m, raw1, n1)
        } else {
            ch_b = Some(raw1.clone());
            blend_fraction = frac;
            ch_a_shift = shift0;
            (m, raw0, n0)
        }
    } else {
        (slot0, raw0, n0)
    };
    Some(PrepBranchOutput {
        raw: raw_chosen,
        ctx: mixed,
        fidx_sel: chosen_idx,
        ch_b,
        blend_fraction,
        e12_pos,
        ch_a_shift,
        sel_empty,
        mixed_frac_blend,
    })
}

#[allow(unused_assignments)]
fn prep_non_exact_transition(
    caches: &mut Caches,
    vfsrc: &DdiVariant,
    interp: &DdiVariant,
    ev: &EventSeg,
    fallback_raw: &Arc<RawFrame>,
    old_raw_idx: usize,
    old_fidx_sel: usize,
    pitch: f32,
    seg_len: usize,
    is_vv: bool,
    xstate: &mut f32,
    template_mode: bool,
) -> Option<(Arc<RawFrame>, CtxData, usize, Option<Arc<RawFrame>>, f32)> {
    let raw_idx = old_raw_idx;
    let fidx_sel = old_fidx_sel;
    let raw = fallback_raw.clone();
    if matches!(ev.seg.mode, SegMode::Sta) {
        // Stationary element mapping scales the frame position by
        // `(sel_count - 1) / (fsrc_count - 1)` when `fsrc` is longer.
        let nfs = vfsrc.offsets.len();
        let nsel = interp.offsets.len();
        let p = raw_idx as f32;
        let q = if nfs > 0 && nsel > 0 && (nfs - 1) > (nsel - 1) {
            let a = p / ((nfs - 1) as f32);
            a * ((nsel - 1) as f32)
        } else {
            p
        };
        let qf = q.floor() as usize;
        let qc = qf + 1;
        let qfr = q - qf as f32;
        let maxi = interp.offsets.len().saturating_sub(1);
        let interp_ctx = match caches.try_frame(interp.offsets[qf.min(maxi)]) {
            Some(a) => {
                if qfr > 1e-6 {
                    if let Some(b) = caches.try_frame(interp.offsets[qc.min(maxi)]) {
                        blend_full(&a.ctx, &b.ctx, qfr)
                    } else {
                        a.ctx.clone()
                    }
                } else {
                    a.ctx.clone()
                }
            }
            None => raw.ctx.clone(),
        };
        let (w, d, _t) = channel_weight(
            caches,
            vfsrc,
            interp,
            pitch,
            true,
            p,
            q,
            0,
            xstate,
            template_mode,
        );
        let mut ctx = if crate::config::flag("V4_NO_STA_BLEND") {
            raw.ctx.clone()
        } else {
            blend_channel_partial(&raw.ctx, &interp_ctx, w)
        };
        ctx.e8 += d;
        Some((raw, ctx, fidx_sel, None, 0.0f32))
    } else {
        let interp_ctx = {
            let t8i = ev.split_len as usize;
            let mut grouped: Option<CtxData> = None;
            if t8i > 0 && t8i < seg_len && !is_vv {
                let (q, _h) = map_interp_q(interp.frame_align, vfsrc.frame_align, raw_idx as f32);
                let qf = q.floor() as usize;
                let qc = qf + 1;
                let qfr = q - qf as f32;
                let maxi = interp.offsets.len().saturating_sub(1);
                let f0 = caches
                    .try_frame(interp.offsets[qf.min(maxi)])
                    .map(|f| f.ctx.clone());
                let f1 = if qfr > 1e-6 {
                    caches
                        .try_frame(interp.offsets[qc.min(maxi)])
                        .map(|f| f.ctx.clone())
                } else {
                    None
                };
                grouped = match (f0, f1) {
                    (Some(a), Some(b)) => Some(blend_full(&a, &b, qfr)),
                    (Some(a), _) => Some(a),
                    _ => None,
                };
            }
            if let Some(c) = grouped {
                c
            } else {
                let (af, bf) = caches.nonempty_range(&vfsrc.offsets)?;
                let (ai, bi) = caches.nonempty_range(&interp.offsets)?;
                let span_f = (bf - af).max(1) as f32;
                let span_i = (bi - ai) as f32;
                let f_rel = (raw_idx.saturating_sub(af)) as f32;
                let start_rel = if ev.seg.mode == SegMode::Tail {
                    ((bf - af) + 1) as f32 * 0.5 + f_rel
                } else {
                    f_rel
                };
                let pos = ai as f32 + start_rel * span_i / span_f;
                let hi = bi as usize;
                let lo_i = (pos.floor() as usize).clamp(ai, hi);
                let hi_i = (lo_i + 1).min(hi);
                let frac = (pos - lo_i as f32).clamp(0.0, 1.0);
                let f0 = caches.try_frame(interp.offsets[lo_i]);
                let f1 = if frac > 1e-6 && hi_i > lo_i {
                    caches.try_frame(interp.offsets[hi_i])
                } else {
                    None
                };
                match (f0, f1) {
                    (Some(a), Some(b)) if frac > 1e-6 => blend_full(&a.ctx, &b.ctx, frac),
                    (Some(a), _) => a.ctx.clone(),
                    _ => raw.ctx.clone(),
                }
            }
        };
        let (q, h) = map_interp_q(interp.frame_align, vfsrc.frame_align, raw_idx as f32);
        let (w, d, _t) = channel_weight(
            caches,
            vfsrc,
            interp,
            pitch,
            false,
            raw_idx as f32,
            q,
            h,
            xstate,
            template_mode,
        );
        let mut ctx = blend_channel_partial(&raw.ctx, &interp_ctx, w);
        ctx.e8 += d;
        Some((raw, ctx, fidx_sel, None, 0.0f32))
    }
}

pub(crate) fn prep_block(
    bank: &DdiBank,
    caches: &mut Caches,
    ev: &EventSeg,
    blk: u32,
    pitch: f32,
    xstate: &mut f32,
    template_mode: bool,
    prev_env_tail: Option<f32>,
    tail_len: f32,
) -> Option<BlockPrep> {
    let table = find_table(bank, &ev.seg.key).expect("table");
    let vfsrc_base_pitch = table.first().map(|v| v.pitch2).unwrap_or(0.0);
    // fsrc comes from the score-selected var_pitch (or the nearest stationary
    // variant); the interpolation variant is chosen by the candidate score
    // against the per-block target pitch.
    let vfsrc = fsrc_variant(table, ev, pitch).unwrap_or_else(|| {
        panic!(
            "no variants for key {:?} mode {:?} var_pitch {} target {} len {}",
            ev.seg.key,
            ev.seg.mode,
            ev.var_pitch,
            ev.target,
            table.len()
        )
    });
    let interp = select_interp_variant(table, vfsrc, pitch).unwrap_or(vfsrc);
    let local = (blk as u32).saturating_sub(ev.start_blk) as usize;
    let seg_len = ev.end_blk.saturating_sub(ev.start_blk).max(1) as usize;
    let is_vv = ev.seg.key.len() == 2
        && is_note_vowel(bank, &ev.seg.key[0])
        && is_note_vowel(bank, &ev.seg.key[1]);
    let exact_transition = !matches!(ev.seg.mode, SegMode::Sta)
        && ev.seg.key.len() == 2
        && (ev.split_len as usize) <= seg_len;
    let old_map = caches.frame_for_mode(
        &vfsrc.offsets,
        local,
        seg_len,
        ev.seg.mode,
        is_vv,
        ev.vowel_split_len as usize,
        vfsrc.frame_align,
        ev.split_len as usize,
        ev.sta_off,
    );
    let old_frame = old_map.and_then(|(offset, raw_idx, fidx)| {
        caches
            .try_frame(offset)
            .map(|frame| (offset, raw_idx, fidx, frame))
    });
    let old_present = old_frame.is_some();
    let (old_raw_idx, old_fidx_sel) = old_frame
        .as_ref()
        .map(|(_, raw_idx, fidx, _)| (*raw_idx, *fidx))
        .unwrap_or((0, 0));
    let fallback_raw = if let Some((_, _, _, frame)) = old_frame {
        frame
    } else if exact_transition {
        std::sync::Arc::new(RawFrame {
            ctx: crate::dse::context::CtxData::default(),
            freqs: Vec::new(),
            levels: Vec::new(),
            phases: Vec::new(),
        })
    } else {
        return None;
    };
    let branch = if exact_transition {
        prep_exact_transition(
            bank,
            caches,
            vfsrc,
            interp,
            ev,
            pitch,
            local,
            seg_len,
            xstate,
            template_mode,
            &fallback_raw,
        )?
    } else {
        let (raw, ctx, fidx_sel, ch_b, blend_fraction) = prep_non_exact_transition(
            caches,
            vfsrc,
            interp,
            ev,
            &fallback_raw,
            old_raw_idx,
            old_fidx_sel,
            pitch,
            seg_len,
            is_vv,
            xstate,
            template_mode,
        )?;
        PrepBranchOutput {
            raw,
            ctx,
            fidx_sel,
            ch_b,
            blend_fraction,
            e12_pos: f32::NAN,
            ch_a_shift: 0.0f32,
            sel_empty: false,
            mixed_frac_blend: false,
        }
    };
    let PrepBranchOutput {
        raw,
        ctx,
        fidx_sel,
        ch_b,
        blend_fraction,
        e12_pos,
        mut ch_a_shift,
        sel_empty,
        mixed_frac_blend,
    } = branch;
    let mut ctx = ctx;
    if !exact_transition {
        ch_a_shift = ctx.e8 - raw.ctx.e8;
    }
    ctx.flags = 0x8000_0000 | (ctx.flags & 0x07f0_0680);
    let mut e40 = [0f32; 10];
    e40[0] = pitch;
    e40[5] = pitch;
    e40[6] = FLT_MAX_NEG;
    e40[7] = FLT_MAX_NEG;
    e40[8] = FLT_MAX_NEG;
    let mut ratio = 0.0f32;
    let ch_b_pitch_v = ch_b.as_ref().map(|b| b.ctx.pitch);
    let ch_b_freqs_v = ch_b.as_ref().map(|b| b.freqs.as_slice());
    align_note_pitch_ex(
        &mut ctx,
        raw.ctx.pitch,
        &raw.freqs,
        ch_b_pitch_v,
        ch_b_freqs_v,
        blend_fraction,
        ev.seg.mode == SegMode::Sta,
        vfsrc.pitch2,
        &mut e40,
        tail_len,
        0.0,
        FLT_MAX_NEG,
        &mut ratio,
    );
    let gate = match ev.seg.mode {
        SegMode::Sta => true,
        SegMode::Tail => local < ev.split_len as usize,
        _ => {
            let fa = vfsrc.frame_align;
            let split_len = ev.split_len as usize;
            let (gs, ge) = if local < split_len {
                (fa[0], fa[1])
            } else {
                (fa[4], fa[5])
            };
            let gs = gs.max(0) as usize;
            let ge = (ge.max(0) as usize).min(vfsrc.offsets.len());
            let mut any = false;
            for i in gs..ge {
                if caches.is_nonempty(vfsrc.offsets[i]) {
                    any = true;
                    break;
                }
            }
            let glen = ge.saturating_sub(gs);
            if local >= split_len && (local - split_len) >= glen {
                any = false;
            }
            if local < split_len
                && split_len > 1
                && glen > 0
                && (local * glen + (split_len - 2)) / (split_len - 1) >= glen
            {
                any = false;
            }
            any
        }
    };
    let sel_sil = ev.seg.key.len() == 2 && {
        let k = if local < ev.split_len as usize {
            &ev.seg.key[0]
        } else {
            &ev.seg.key[1]
        };
        k == "Sil"
    };
    let (mut ctx, _gate_heur) = if sel_sil || sel_empty {
        ctx.flags = 0x8000_0000;
        ctx.pitch = FLT_MAX_NEG;
        ctx.rows_a.clear();
        ctx.rows_b.clear();
        (ctx, false)
    } else {
        (ctx, gate)
    };
    let gate = (ctx.flags & 0x200) != 0 && ctx.pitch > FLT_MAX_NEG;
    if mixed_frac_blend {
        if let Some(v) = prev_env_tail {
            if let Some(last) = ctx.env.points.last_mut() {
                last.1 = v;
            }
        }
    }
    Some(BlockPrep {
        ctx,
        raw,
        fidx_sel,
        vfsrc_pitch: vfsrc.pitch,
        vfsrc_pitch2: vfsrc.pitch2,
        vfsrc_base_pitch,
        ratio,
        gate,
        e12_pos,
        ch_a_shift,
    })
}
