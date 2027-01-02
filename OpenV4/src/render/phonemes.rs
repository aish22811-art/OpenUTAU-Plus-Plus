//! Japanese lyric/phoneme mapping and phoneme classification helpers.

use super::*;

/// Kana / small-kana lyric -> (consonant phoneme, vowel phoneme).
pub(crate) fn kana_phonemes(lyric: &str) -> (Option<&'static str>, Option<&'static str>) {
    let s = lyric.trim_end_matches("_0");
    kana_phonemes_known(s).unwrap_or_else(|| {
        let v = if s.ends_with('i') {
            "i"
        } else if s.ends_with('u') {
            "M"
        } else if s.ends_with('e') {
            "e"
        } else if s.ends_with('o') {
            "o"
        } else {
            "a"
        };
        (None, Some(v))
    })
}

pub(crate) fn kana_phonemes_known(s: &str) -> Option<(Option<&'static str>, Option<&'static str>)> {
    Some(match s {
        "あ" | "a" => (None, Some("a")),
        "い" | "i" => (None, Some("i")),
        "う" | "u" => (None, Some("M")),
        "え" | "e" => (None, Some("e")),
        "お" | "o" => (None, Some("o")),
        "ん" | "N" => (None, Some("N")),
        "っ" => (None, None),
        "どん" => (Some("d"), Some("o")),
        "か" | "ka" => (Some("k"), Some("a")),
        "き" | "ki" => (Some("k'"), Some("i")),
        "く" | "ku" => (Some("k"), Some("M")),
        "け" | "ke" => (Some("k"), Some("e")),
        "こ" | "ko" => (Some("k"), Some("o")),
        "が" | "ga" => (Some("g"), Some("a")),
        "ぎ" | "gi" => (Some("g'"), Some("i")),
        "ぐ" | "gu" => (Some("g"), Some("M")),
        "げ" | "ge" => (Some("g"), Some("e")),
        "ご" | "go" => (Some("g"), Some("o")),
        "さ" | "sa" => (Some("s"), Some("a")),
        "し" | "shi" | "si" => (Some("S"), Some("i")),
        "す" | "su" => (Some("s"), Some("M")),
        "せ" | "se" => (Some("s"), Some("e")),
        "そ" | "so" => (Some("s"), Some("o")),
        "ざ" | "za" => (Some("z"), Some("a")),
        "じ" | "ji" | "zi" => (Some("dZ"), Some("i")),
        "ず" | "zu" => (Some("dz"), Some("M")),
        "ぜ" | "ze" => (Some("z"), Some("e")),
        "ぞ" | "zo" => (Some("z"), Some("o")),
        "た" | "ta" => (Some("t"), Some("a")),
        "ち" | "chi" | "ti" => (Some("tS"), Some("i")),
        "つ" | "tsu" | "tu" => (Some("ts"), Some("M")),
        "て" | "te" => (Some("t"), Some("e")),
        "と" | "to" => (Some("t"), Some("o")),
        "だ" | "da" => (Some("d"), Some("a")),
        "で" | "de" => (Some("d"), Some("e")),
        "ど" | "do" => (Some("d"), Some("o")),
        "な" | "na" => (Some("n"), Some("a")),
        "に" | "ni" => (Some("J"), Some("i")),
        "ぬ" | "nu" => (Some("n"), Some("M")),
        "ね" | "ne" => (Some("n"), Some("e")),
        "の" | "no" => (Some("n"), Some("o")),
        "は" | "ha" => (Some("h"), Some("a")),
        "ひ" | "hi" => (Some("C"), Some("i")),
        "ふ" | "fu" | "hu" => (Some("p\\"), Some("M")),
        "へ" | "he" => (Some("h"), Some("e")),
        "ほ" | "ho" => (Some("h"), Some("o")),
        "ば" | "ba" => (Some("b"), Some("a")),
        "び" | "bi" => (Some("b'"), Some("i")),
        "ぶ" | "bu" => (Some("b"), Some("M")),
        "べ" | "be" => (Some("b"), Some("e")),
        "ぼ" | "bo" => (Some("b"), Some("o")),
        "ぱ" | "pa" => (Some("p"), Some("a")),
        "ぴ" | "pi" => (Some("p'"), Some("i")),
        "ぷ" | "pu" => (Some("p"), Some("M")),
        "ぺ" | "pe" => (Some("p"), Some("e")),
        "ぽ" | "po" => (Some("p"), Some("o")),
        "ま" | "ma" => (Some("m"), Some("a")),
        "み" | "mi" => (Some("m'"), Some("i")),
        "む" | "mu" => (Some("m"), Some("M")),
        "め" | "me" => (Some("m"), Some("e")),
        "も" | "mo" => (Some("m"), Some("o")),
        "や" | "ya" => (Some("j"), Some("a")),
        "ゆ" | "yu" => (Some("j"), Some("M")),
        "よ" | "yo" => (Some("j"), Some("o")),
        "ら" | "ra" => (Some("4"), Some("a")),
        "り" | "ri" => (Some("4'"), Some("i")),
        "る" | "ru" => (Some("4"), Some("M")),
        "れ" | "re" => (Some("4"), Some("e")),
        "ろ" | "ro" => (Some("4"), Some("o")),
        "わ" | "wa" => (Some("w"), Some("a")),
        "を" | "wo" | "o2" => (None, Some("o")),
        "きゃ" | "kya" => (Some("k'"), Some("a")),
        "きゅ" | "kyu" => (Some("k'"), Some("M")),
        "きょ" | "kyo" => (Some("k'"), Some("o")),
        "ぎゃ" | "gya" => (Some("g'"), Some("a")),
        "ぎゅ" | "gyu" => (Some("g'"), Some("M")),
        "ぎょ" | "gyo" => (Some("g'"), Some("o")),
        "しゃ" | "sha" => (Some("S"), Some("a")),
        "しゅ" | "shu" => (Some("S"), Some("M")),
        "しょ" | "sho" => (Some("S"), Some("o")),
        "じゃ" | "ja" | "jya" => (Some("dZ"), Some("a")),
        "じゅ" | "ju" | "jyu" => (Some("dZ"), Some("M")),
        "じょ" | "jo" | "jyo" => (Some("dZ"), Some("o")),
        "ちゃ" | "cha" => (Some("tS"), Some("a")),
        "ちゅ" | "chu" => (Some("tS"), Some("M")),
        "ちょ" | "cho" => (Some("tS"), Some("o")),
        "にゃ" | "nya" => (Some("J"), Some("a")),
        "にゅ" | "nyu" => (Some("J"), Some("M")),
        "にょ" | "nyo" => (Some("J"), Some("o")),
        "ひゃ" | "hya" => (Some("C"), Some("a")),
        "ひゅ" | "hyu" => (Some("C"), Some("M")),
        "ひょ" | "hyo" => (Some("C"), Some("o")),
        "びゃ" | "bya" => (Some("b'"), Some("a")),
        "びゅ" | "byu" => (Some("b'"), Some("M")),
        "びょ" | "byo" => (Some("b'"), Some("o")),
        "ぴゃ" | "pya" => (Some("p'"), Some("a")),
        "ぴゅ" | "pyu" => (Some("p'"), Some("M")),
        "ぴょ" | "pyo" => (Some("p'"), Some("o")),
        "みゃ" | "mya" => (Some("m'"), Some("a")),
        "みゅ" | "myu" => (Some("m'"), Some("M")),
        "みょ" | "myo" => (Some("m'"), Some("o")),
        "りゃ" | "rya" => (Some("4'"), Some("a")),
        "りゅ" | "ryu" => (Some("4'"), Some("M")),
        "りょ" | "ryo" => (Some("4'"), Some("o")),
        "ふぁ" | "fa" => (Some("p\\"), Some("a")),
        "ふぃ" | "fi" => (Some("p'"), Some("i")),
        "ふぇ" | "fe" => (Some("p\\"), Some("e")),
        "ふぉ" | "fo" => (Some("p\\"), Some("o")),
        _ => return None,
    })
}

pub(crate) fn kana_rows(lyric: &str) -> Vec<String> {
    let s = lyric.trim_end_matches("_0");
    if s == "どん" {
        return vec!["d".to_string(), "o".to_string(), "N".to_string()];
    }
    let (c, v) = kana_phonemes(s);
    let mut out = Vec::new();
    if let Some(c) = c {
        out.push(c.to_string());
    }
    if let Some(v) = v {
        out.push(v.to_string());
    }
    out
}

pub(crate) fn kana_rows_known(lyric: &str) -> Option<Vec<String>> {
    let s = lyric.trim_end_matches("_0");
    if s == "どん" {
        return Some(vec!["d".to_string(), "o".to_string(), "N".to_string()]);
    }
    let (c, v) = kana_phonemes_known(s)?;
    let mut out = Vec::new();
    if let Some(c) = c {
        out.push(c.to_string());
    }
    if let Some(v) = v {
        out.push(v.to_string());
    }
    Some(out)
}

/// Front-end-neutral input: `a+b+c` (optionally with `_0` suffixes) means the
/// lyric field already carries editor/VSQX phoneme rows; use them verbatim.
/// Otherwise fall back to the Japanese kana/romaji frontend.
pub(crate) fn lyric_rows(lyric: &str) -> Vec<String> {
    let s = lyric.trim_end_matches("_0");
    if s.contains('+') {
        return s
            .split('+')
            .map(|p| p.trim().trim_end_matches("_0").to_string())
            .filter(|p| !p.is_empty())
            .collect();
    }
    kana_rows(lyric)
}

pub(crate) fn is_note_vowel(bank: &DdiBank, p: &str) -> bool {
    bank.in_group(p, "Vowels")
}

/// Phoneme category factor used when scaling phoneme durations.
/// Group membership comes from the voicebank PHG2 table.
pub(crate) fn category_factor(bank: &DdiBank, ph: &str) -> f32 {
    if ph == "Silence" || bank.in_group(ph, "Silence") {
        return f32::from_bits(0x3f01_0204); // 0.5039370060
    }
    match bank.phoneme_group(ph) {
        Some("Nasals" | "Liquids" | "Semivowels") => f32::from_bits(0x3f4d_9b36), // 0.8031495810
        _ => f32::from_bits(0x3f1b_366d),                                         // 0.6062992215
    }
}

/// Phoneme classes that can be time-stretched, derived from the voicebank
/// PHG2 groups.
pub(crate) fn stretch_flag0(bank: &DdiBank, ph: &str) -> bool {
    matches!(
        bank.phoneme_group(ph),
        Some(
            "Vowels"
                | "Nasals"
                | "Liquids"
                | "Semivowels"
                | "VoicedFricatives"
                | "VoicedAffricates"
                | "VoicedPlosives"
        )
    )
}

/// Phoneme category used for boundary rebalancing.
/// 0 = vowels/other, 1 = nasals and liquids, 2 = affricates and plosives,
/// 3 = unvoiced fricatives, 4 = semivowels and voiced fricatives.
/// Groups come from the voicebank PHG2 categories.
pub(crate) fn phoneme_cat(bank: &DdiBank, ph: &str) -> u8 {
    match bank.phoneme_group(ph) {
        Some("Nasals" | "Liquids") => 1,
        Some("UnvoicedAffricates" | "VoicedAffricates" | "UnvoicedPlosives" | "VoicedPlosives") => {
            2
        }
        Some("UnvoicedFricatives") => 3,
        Some("Semivowels" | "VoicedFricatives") => 4,
        _ => 0,
    }
}

pub(crate) fn is_unvoiced_plosive_affr(bank: &DdiBank, ph: &str) -> bool {
    matches!(
        bank.phoneme_group(ph),
        Some("UnvoicedPlosives" | "UnvoicedAffricates")
    )
}

pub(crate) fn is_nasal_liquid(bank: &DdiBank, ph: &str) -> bool {
    matches!(bank.phoneme_group(ph), Some("Nasals" | "Liquids"))
}

pub(crate) fn is_semivowel_voiced_fric(bank: &DdiBank, ph: &str) -> bool {
    matches!(
        bank.phoneme_group(ph),
        Some("Semivowels" | "VoicedFricatives")
    )
}

pub(crate) fn is_unvoiced_fricative(bank: &DdiBank, ph: &str) -> bool {
    bank.in_group(ph, "UnvoicedFricatives")
}

pub(crate) fn is_plosive_affricate(bank: &DdiBank, ph: &str) -> bool {
    matches!(
        bank.phoneme_group(ph),
        Some("UnvoicedPlosives" | "VoicedPlosives" | "UnvoicedAffricates" | "VoicedAffricates")
    )
}

pub(crate) fn phoneme_id(bank: &DdiBank, p: &str) -> u32 {
    bank.phoneme_id(p)
}

pub(crate) fn id_in_active_list(bank: &DdiBank, id: u32) -> bool {
    // Check membership in the voicebank's "Vowels" group rather than a fixed
    // Japanese phoneme ID list.
    bank.in_group_id(id, "Vowels")
}

pub(crate) fn art_uses_pblk(mode: SegMode) -> bool {
    matches!(mode, SegMode::LeadCv | SegMode::LeadVowel)
}
