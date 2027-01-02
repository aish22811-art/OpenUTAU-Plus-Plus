//! DDI voicebank table parser for STA phonemes, ART phoneme transitions,
//! PHDC phoneme metadata, and PHG2 groups from a `.ddi` voicebank file.

use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct DdiVariant {
    /// Nominal pitch (DDI `pitch1`), used for variant selection, channel
    /// weights, and the timbre x-axis.
    pub pitch: f32,
    /// Recorded/actual pitch (DDI `pitch2`), used for level ratios and pitch
    /// calculations.
    pub pitch2: f32,
    pub duration: f64,
    pub pcm_base: u64,
    pub offsets: Vec<u64>,
    /// Frame alignment bounds: two groups of {start, end, start2, end2} i32 values.
    pub frame_align: [i32; 8],
}

/// One DDI PHDC phoneme entry.  `voiced` is the PHDC voicing flag;
/// `id`/`group` come from the DDI PHG2 phoneme-group table when present.
#[derive(Debug, Clone)]
pub struct PhonemeInfo {
    pub name: String,
    pub voiced: bool,
    pub id: Option<u32>,
    pub group: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DdiBank {
    pub sta: HashMap<String, Vec<DdiVariant>>,
    pub art: HashMap<String, Vec<DdiVariant>>,
    /// PHDC symbol table keyed by phoneme name.
    pub phonemes: HashMap<String, PhonemeInfo>,
    /// PHG2 groups: group name -> sorted numeric phoneme IDs (source: DDI).
    pub phoneme_groups: HashMap<String, Vec<u32>>,
    /// Reverse PHG2 mapping: numeric ID -> canonical symbol (source: DDI).
    pub id_to_phoneme: HashMap<u32, String>,
}

impl DdiBank {
    /// Parse a voicebank `.ddi` file (STA/ART/PHDC tables).
    pub fn load_ddi_file(path: &str) -> Self {
        Self::try_load_ddi_file(path).unwrap_or_else(|e| panic!("read voicebank ddi {path}: {e}"))
    }

    pub fn try_load_ddi_file(path: &str) -> Result<Self, String> {
        let data = std::fs::read(path).map_err(|e| format!("read voicebank ddi {path}: {e}"))?;
        Ok(Self::from_ddi_bytes(&data))
    }

    fn from_ddi_bytes(b: &[u8]) -> Self {
        let mut cur = DdiCursor { b, o: 0 };

        // ---- PHDC + PHG2 metadata ----
        let mut phonemes: HashMap<String, PhonemeInfo> = HashMap::new();
        let mut phoneme_groups: HashMap<String, Vec<u32>> = HashMap::new();
        let mut id_to_phoneme: HashMap<u32, String> = HashMap::new();
        if let Some(pos) = find_bytes(b, b"PHDC") {
            cur.o = pos;
            cur.expect_bytes(b"PHDC");
            let _phdc_size = cur.u32();
            assert_eq!(cur.u32(), 4);
            let n_ph = cur.u32() as usize;
            let mut voiced_names = Vec::new();
            let mut unvoiced_names = Vec::new();
            for _ in 0..n_ph {
                let raw = cur.bytes(0x1F);
                let flag = raw[0x1E];
                assert!(flag == 0 || flag == 1);
                let name = String::from_utf8_lossy(&raw[..0x1E])
                    .trim_end_matches('\0')
                    .to_string();
                if flag == 0 {
                    voiced_names.push(name);
                } else {
                    unvoiced_names.push(name);
                }
            }
            for name in voiced_names {
                phonemes.insert(
                    name.clone(),
                    PhonemeInfo {
                        name,
                        voiced: true,
                        id: None,
                        group: None,
                    },
                );
            }
            for name in unvoiced_names {
                phonemes.insert(
                    name.clone(),
                    PhonemeInfo {
                        name,
                        voiced: false,
                        id: None,
                        group: None,
                    },
                );
            }
            cur.expect_bytes(b"PHG2");
            let _phg2_size = cur.u32();
            let ng = cur.u32() as usize;
            for _ in 0..ng {
                let gname = cur.string();
                let ne = cur.u32() as usize;
                let mut ids = Vec::with_capacity(ne);
                for _ in 0..ne {
                    let gid = cur.u32();
                    let sym = cur.string();
                    ids.push(gid);
                    id_to_phoneme.insert(gid, sym.clone());
                    let info = phonemes.entry(sym.clone()).or_insert(PhonemeInfo {
                        name: sym,
                        voiced: false,
                        id: None,
                        group: None,
                    });
                    info.id = Some(gid);
                    info.group = Some(gname.clone());
                }
                assert_eq!(cur.u32(), 0);
                ids.sort_unstable();
                phoneme_groups.insert(gname, ids);
            }
        }

        // ---- STA ----
        let mut sta: HashMap<String, Vec<DdiVariant>> = HashMap::new();
        let sta_sig = [0u8; 8];
        let mut sta_tag = Vec::with_capacity(12);
        sta_tag.extend_from_slice(&sta_sig);
        sta_tag.extend_from_slice(b"STA ");
        let sta_pos = find_bytes(b, &sta_tag).expect("STA block not found in DDI");
        let mut arr = find_reverse(b, b"ARR ", sta_pos).expect("STA ARR not found");
        arr = arr.saturating_sub(8);
        cur.o = arr;
        assert_eq!(cur.u64(), 0);
        let _arr_cnt = cur.read_arr();
        assert_eq!(cur.u64(), 0);
        cur.expect_bytes(b"STA ");
        let _ = cur.u32();
        assert_eq!(cur.u64(), 1);
        let stau_num = cur.u32() as usize;
        for _ in 0..stau_num {
            assert_eq!(cur.u64(), 0);
            cur.expect_bytes(b"STAu");
            let _ = cur.u32();
            assert_eq!(cur.u32(), 1);
            assert_eq!(cur.u32(), 0);
            let _stau_idx = cur.u32();
            assert_eq!(cur.u64(), u64::MAX);
            let stap_num = cur.u32() as usize;
            let mut variants = Vec::with_capacity(stap_num);
            for _ in 0..stap_num {
                assert_eq!(cur.u64(), 0);
                cur.expect_bytes(b"STAp");
                let _ = cur.u32();
                assert_eq!(cur.u32(), 0);
                assert_eq!(cur.u32(), 1);
                let duration = cur.f64();
                assert_eq!(cur.u16(), 1);
                let pitch = cur.f32();
                let pitch2 = cur.f32();
                let _unknown2 = cur.u32(); // unknown field, likely stored as f32
                let _dynamics = cur.u32();
                let _tempo = cur.u32();
                assert_eq!(cur.u32(), 0);
                assert_eq!(cur.u32(), 2);
                assert_eq!(cur.u64(), 0x3D);
                cur.expect_bytes(b"EMPT");
                let _ = cur.u32();
                assert_eq!(cur.string(), "SND");
                let _snd_len = cur.u32();
                assert_eq!(cur.u32(), 0);
                cur.expect_bytes(b"EMPT");
                let _ = cur.u32();
                assert_eq!(cur.string(), "EpR");
                let _ = cur.u32();
                let epr_num = cur.u32() as usize;
                let mut offsets = Vec::with_capacity(epr_num);
                for _ in 0..epr_num {
                    offsets.push(cur.u64());
                }
                let _fs = cur.u32();
                assert_eq!(cur.u16(), 1);
                let _snd_identifier = cur.u32();
                let pcm_base = cur.u64();
                cur.skip(0x10);
                let _stap_idx = cur.string();
                variants.push(DdiVariant {
                    pitch,
                    pitch2,
                    duration,
                    pcm_base,
                    offsets,
                    frame_align: [0; 8],
                });
            }
            let phoneme = cur.string();
            variants.sort_by(|a, c| a.pitch.total_cmp(&c.pitch));
            sta.insert(phoneme, variants);
        }
        assert_eq!(cur.string(), "normal");
        assert_eq!(cur.string(), "stationary");

        // ---- ART ----
        let mut art_tag = Vec::with_capacity(12);
        art_tag.extend_from_slice(&[0u8; 8]);
        art_tag.extend_from_slice(b"ART ");
        let art_pos0 = find_bytes(b, &art_tag).expect("ART block not found in DDI");
        let mut arr = find_reverse(b, b"ARR ", art_pos0).expect("ART ARR not found");
        arr = arr.saturating_sub(8);
        cur.o = arr;
        let _ = cur.u64();
        assert_ne!(cur.read_arr(), 0);
        let mut art_blocks = Vec::new();
        loop {
            let save = cur.o;
            let start = cur.bytes(8);
            if start != [0u8; 8] && start != [0xFFu8; 8] {
                cur.o = save;
                assert_eq!(cur.string(), "articulation");
                break;
            }
            cur.expect_bytes(b"ART ");
            let (blk, _idx) = cur.read_art_block();
            art_blocks.push(blk);
        }
        let mut art: HashMap<String, Vec<DdiVariant>> = HashMap::new();
        for blk in &art_blocks {
            let mut prefix = vec![blk.phoneme.clone()];
            collect_art_variants(blk, &mut prefix, &mut art);
        }
        for vs in art.values_mut() {
            vs.sort_by(|a, c| a.pitch.total_cmp(&c.pitch));
        }
        Self {
            sta,
            art,
            phonemes,
            phoneme_groups,
            id_to_phoneme,
        }
    }

    /// PHDC/PHG2 numeric phoneme ID, or `u32::MAX` when absent.
    pub fn phoneme_id(&self, name: &str) -> u32 {
        self.phonemes
            .get(name)
            .and_then(|p| p.id)
            .unwrap_or(0xffff_ffff)
    }

    pub fn phoneme_group(&self, name: &str) -> Option<&str> {
        self.phonemes.get(name).and_then(|p| p.group.as_deref())
    }

    pub fn in_group(&self, name: &str, group: &str) -> bool {
        self.phoneme_group(name) == Some(group)
    }

    pub fn in_group_id(&self, id: u32, group: &str) -> bool {
        self.phoneme_groups
            .get(group)
            .map(|ids| ids.binary_search(&id).is_ok())
            .unwrap_or(false)
    }

    pub fn phoneme_name(&self, id: u32) -> Option<&str> {
        self.id_to_phoneme.get(&id).map(|s| s.as_str())
    }

    pub fn phoneme_voiced(&self, name: &str) -> Option<bool> {
        self.phonemes.get(name).map(|p| p.voiced)
    }

    pub fn get_sta(&self, phoneme: &str) -> Option<&Vec<DdiVariant>> {
        self.sta.get(phoneme)
    }

    pub fn get_art(&self, seq: &[&str]) -> Option<&Vec<DdiVariant>> {
        self.art.get(&seq.join("\x1f"))
    }
}

struct DdiCursor<'a> {
    b: &'a [u8],
    o: usize,
}
impl<'a> DdiCursor<'a> {
    fn bytes(&mut self, n: usize) -> &'a [u8] {
        let v = &self.b[self.o..self.o + n];
        self.o += n;
        v
    }
    fn skip(&mut self, n: usize) {
        self.o += n;
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.bytes(2).try_into().unwrap())
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.bytes(4).try_into().unwrap())
    }
    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.bytes(8).try_into().unwrap())
    }
    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.bytes(4).try_into().unwrap())
    }
    fn f64(&mut self) -> f64 {
        f64::from_le_bytes(self.bytes(8).try_into().unwrap())
    }
    fn expect_bytes(&mut self, exp: &[u8]) {
        let got = self.bytes(exp.len());
        assert_eq!(got, exp, "DDI tag mismatch at {:#x}", self.o - exp.len());
    }
    fn string(&mut self) -> String {
        let n = self.u32() as usize;
        String::from_utf8_lossy(self.bytes(n)).into_owned()
    }
    fn read_arr(&mut self) -> u32 {
        self.expect_bytes(b"ARR ");
        let _ = self.u32();
        assert_eq!(self.u64(), 1);
        self.u32()
    }
    fn read_art_block(&mut self) -> (ArtBlock, u32) {
        let _ = self.u32();
        assert_eq!(self.u32(), 1);
        assert_eq!(self.u32(), 0);
        let art_idx = self.u32();
        let artu_num = self.u32() as usize;
        let mut artus = Vec::new();
        let mut arts = Vec::new();
        for _ in 0..artu_num {
            assert_eq!(self.u64(), 0);
            let tag_save = self.o;
            let tag = self.bytes(4);
            if tag == b"ART " {
                let (sub, _idx) = self.read_art_block();
                arts.push(sub);
                continue;
            }
            self.o = tag_save;
            self.expect_bytes(b"ARTu");
            let _ = self.u32();
            assert_eq!(self.u32(), 0);
            assert_eq!(self.u32(), 0);
            let _artu_idx = self.u32();
            assert!(matches!(self.u64(), 0 | 1));
            let _ = self.u32();
            self.expect_bytes(&[0xFF; 4]);
            let artp_num = self.u32() as usize;
            let mut variants = Vec::with_capacity(artp_num);
            for _ in 0..artp_num {
                let _dev_artp_offset = self.u64();
                self.expect_bytes(b"ARTp");
                let _ = self.u32();
                assert_eq!(self.u32(), 0);
                assert_eq!(self.u32(), 1);
                let duration = self.f64();
                assert_eq!(self.u16(), 1);
                let pitch = self.f32();
                let pitch2 = self.f32();
                let _unknown2 = self.u32();
                let _dynamics = self.u32();
                let _tempo = self.u32();
                assert_eq!(self.u32(), 2);
                let _artp_idx = self.u64();
                self.expect_bytes(b"EMPT");
                let _ = self.u32();
                assert_eq!(self.string(), "SND");
                let _snd_len_phoneme = self.u32();
                assert_eq!(self.u32(), 0);
                self.expect_bytes(b"EMPT");
                let _ = self.u32();
                assert_eq!(self.string(), "EpR");
                let first = self.u32();
                let epr_num = if first == u32::MAX {
                    self.u32() as usize
                } else {
                    first as usize
                };
                let mut offsets = Vec::with_capacity(epr_num);
                for _ in 0..epr_num {
                    offsets.push(self.u64());
                }
                let _fs = self.u32();
                assert_eq!(self.u16(), 1);
                let _snd_identifier = self.u32();
                let _snd_offset = self.u64();
                let pcm_base = self.u64();
                // Frame align block ends right before the length-prefixed
                // "default" string.
                let look = &self.b[self.o..(self.o + 1024).min(self.b.len())];
                let def_pos = find_bytes(look, b"default").expect("default marker in ART");
                let align_len = def_pos.saturating_sub(4);
                let align = self.bytes(align_len);
                let mut fa = [0i32; 8];
                let mut fi = 0usize;
                if align_len > 4 {
                    let group_num = u32::from_le_bytes(align[0..4].try_into().unwrap()) as usize;
                    let mut p = 4usize;
                    for _ in 0..group_num {
                        for _ in 0..4 {
                            if p + 4 <= align.len() && fi < 8 {
                                fa[fi] = i32::from_le_bytes(align[p..p + 4].try_into().unwrap());
                                fi += 1;
                            }
                            p += 4;
                        }
                    }
                } else {
                    let mut p = 0usize;
                    while p + 4 <= align.len() && fi < 8 {
                        fa[fi] = i32::from_le_bytes(align[p..p + 4].try_into().unwrap());
                        fi += 1;
                        p += 4;
                    }
                }
                assert_eq!(self.string(), "default");
                variants.push(DdiVariant {
                    pitch,
                    pitch2,
                    duration,
                    pcm_base,
                    offsets,
                    frame_align: fa,
                });
            }
            let phoneme = self.string();
            artus.push(ArtUnit { phoneme, variants });
        }
        let phoneme = self.string();
        (
            ArtBlock {
                phoneme,
                artus,
                arts,
            },
            art_idx,
        )
    }
}

struct ArtUnit {
    phoneme: String,
    variants: Vec<DdiVariant>,
}
struct ArtBlock {
    phoneme: String,
    artus: Vec<ArtUnit>,
    arts: Vec<ArtBlock>,
}

fn collect_art_variants(
    blk: &ArtBlock,
    prefix: &mut Vec<String>,
    out: &mut HashMap<String, Vec<DdiVariant>>,
) {
    for au in &blk.artus {
        if au.variants.is_empty() {
            continue;
        }
        let mut key = prefix.clone();
        key.push(au.phoneme.clone());
        out.insert(key.join("\x1f"), au.variants.clone());
    }
    for sa in &blk.arts {
        prefix.push(sa.phoneme.clone());
        collect_art_variants(sa, prefix, out);
        prefix.pop();
    }
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

fn find_reverse(hay: &[u8], needle: &[u8], before: usize) -> Option<usize> {
    if needle.is_empty() || before < needle.len() {
        return None;
    }
    let end = before.min(hay.len());
    hay[..end].windows(needle.len()).rposition(|w| w == needle)
}

/// Pick the starting variant and an interpolation partner for a target pitch in cents.
/// Chooses the variant nearest the target (clamped to the table range), the adjacent
/// variant, and the weight as the fraction between their recorded pitches.
pub fn pick_variants<'a>(
    variants: &'a [DdiVariant],
    target: f32,
) -> Option<(&'a DdiVariant, &'a DdiVariant, f32)> {
    if variants.is_empty() {
        return None;
    }
    if variants.len() == 1 {
        return Some((&variants[0], &variants[0], 0.0));
    }
    // The score builder selects the variant nearest the actual pitch shifted
    // by -30 cents for both STA and ART tables.
    let target = target - 30.0f32;
    if target <= variants[0].pitch {
        return Some((&variants[0], &variants[0], 0.0));
    }
    let n = variants.len();
    if target >= variants[n - 1].pitch {
        return Some((&variants[n - 1], &variants[n - 1], 0.0));
    }
    let mut i = 0usize;
    while i + 1 < n && variants[i + 1].pitch <= target {
        i += 1;
    }
    let a = &variants[i];
    let b = &variants[i + 1];
    let (fsrc, interp) = if (target - a.pitch).abs() <= (target - b.pitch).abs() {
        (a, b)
    } else {
        (b, a)
    };
    let d = interp.pitch - fsrc.pitch;
    let w = if d != 0.0 {
        ((target - fsrc.pitch) / d).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some((fsrc, interp, w))
}

/// ART transition elements are selected nearest to the current actual pitch
/// (`target`); the blending weight uses the same target pitch.
pub fn pick_variants_art<'a>(
    variants: &'a [DdiVariant],
    target: f32,
) -> Option<(&'a DdiVariant, &'a DdiVariant, f32)> {
    if variants.is_empty() {
        return None;
    }
    let fsrc = pick_nearest(variants, target)?;
    if variants.len() == 1 {
        return Some((fsrc, fsrc, 0.0));
    }
    // Pick the neighbour on the target side of fsrc, at least 100 cents away
    // when possible.
    let up = target >= fsrc.pitch;
    let mut best: Option<&DdiVariant> = None;
    for v in variants {
        if std::ptr::eq(v, fsrc) {
            continue;
        }
        let ok = if up {
            v.pitch > fsrc.pitch + 100.0
        } else {
            v.pitch < fsrc.pitch - 100.0
        };
        if ok {
            match best {
                None => best = Some(v),
                Some(b) if (v.pitch - fsrc.pitch).abs() < (b.pitch - fsrc.pitch).abs() => {
                    best = Some(v)
                }
                _ => {}
            }
        }
    }
    let interp = best.unwrap_or(fsrc);
    let d = interp.pitch - fsrc.pitch;
    let w = if d != 0.0 {
        ((target - fsrc.pitch) / d).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some((fsrc, interp, w))
}

/// Select the nearest-pitch variant (ties prefer the lower variant;
/// no -30 cent shift and no interpolation pair).
pub fn pick_nearest<'a>(variants: &'a [DdiVariant], target: f32) -> Option<&'a DdiVariant> {
    if variants.is_empty() {
        return None;
    }
    let mut best = &variants[0];
    let mut best_d = (best.pitch - target).abs();
    for v in &variants[1..] {
        let d = (v.pitch - target).abs();
        if d < best_d - 1e-6 {
            best = v;
            best_d = d;
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ddi_direct_has_clean_a_variants() {
        // Set V4_TEST_DDI to a MIKU_V4X_Original_EVEC.ddi path to run.
        let path = match std::env::var("V4_TEST_DDI") {
            Ok(p) => p,
            Err(_) => return,
        };
        let bank = DdiBank::load_ddi_file(&path);
        let a = bank.get_sta("a").expect("a");
        assert!(a.len() >= 4);
        assert_eq!(a[2].pcm_base, 0x867d_3cd8);
        assert!(a[2].offsets.len() > 50);
        let sa = bank.get_art(&["Sil", "a"]).expect("Sil a");
        assert!(sa.len() >= 4);
        assert_eq!(sa[3].pcm_base, 0x4b51_71a8);
    }
}
