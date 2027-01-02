//! Recorded VOCALOID4 breath sounds (`Wav_Breaths/*_br01..05.wav`).
//!
//! Breath phonemes (`br`, `br1`..`br5`) have no stationary DDB frames; the
//! voicebanks ship standalone mono WAV recordings. This module discovers the
//! set matching the loaded bank, decodes the WAV, trims silence, normalizes
//! loudness, and fits the recording to the breath note duration.

use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const SAMPLE_RATE: u32 = 44_100;
/// Target RMS of the audible portion of a breath at velocity 64.
const TARGET_RMS: f32 = 0.015;
const MAX_PEAK: f32 = 0.25;
const TRIM_RATIO: f32 = 0.02;
const PRE_ROLL_SECONDS: f32 = 0.005;
const POST_ROLL_SECONDS: f32 = 0.015;
const MAX_SCAN_DEPTH: usize = 6;

/// Breath label/variation mapper: `br` (and `息`) -> 1, `br1`..`br5` -> N.
pub(crate) fn breath_variation(label: &str) -> Option<u8> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "br" || trimmed == "息" {
        return Some(1);
    }
    let rest = lower.strip_prefix("br")?;
    let value = rest.parse::<u32>().ok()?;
    (1..=5).contains(&value).then_some(value as u8)
}

fn parse_file_breath_stem(stem: &str) -> Option<(u8, String)> {
    let lower = stem.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut digit_start = bytes.len();
    while digit_start > 0 && bytes[digit_start - 1].is_ascii_digit() {
        digit_start -= 1;
    }
    if digit_start == bytes.len() || digit_start < 2 {
        return None;
    }
    if &bytes[digit_start - 2..digit_start] != b"br" {
        return None;
    }
    let value = lower[digit_start..].parse::<u32>().ok()?;
    if !(1..=5).contains(&value) {
        return None;
    }
    let prefix = stem[..digit_start - 2]
        .trim_end_matches(|c: char| matches!(c, '_' | '-' | ' ' | '.'))
        .to_string();
    Some((value as u8, prefix))
}

fn tokenize(value: &str) -> HashSet<String> {
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| token.len() >= 2)
        .map(|token| token.to_ascii_lowercase())
        .collect()
}

struct BreathSet {
    prefix_tokens: HashSet<String>,
    normalized_prefix: String,
    files: HashMap<u8, PathBuf>,
}

fn normalize_hint(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn collect_wavs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_wavs(&path, depth + 1, out);
        } else if file_type.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
        {
            out.push(path);
        }
    }
}

fn set_score(set: &BreathSet, hints: &[String]) -> i64 {
    let mut best = i64::MIN;
    for hint in hints {
        let tokens = tokenize(hint);
        if tokens.is_empty() {
            continue;
        }
        let matched = set
            .prefix_tokens
            .iter()
            .filter(|token| tokens.contains(*token))
            .count() as i64;
        let missing = tokens
            .iter()
            .filter(|token| !set.prefix_tokens.contains(*token))
            .count() as i64;
        let extra = set
            .prefix_tokens
            .iter()
            .filter(|token| !tokens.contains(*token))
            .count() as i64;
        let normalized = normalize_hint(hint);
        let exact = if !normalized.is_empty() && normalized == set.normalized_prefix {
            8
        } else if !normalized.is_empty()
            && !set.normalized_prefix.is_empty()
            && (set.normalized_prefix.contains(&normalized)
                || normalized.contains(&set.normalized_prefix))
        {
            3
        } else {
            0
        };
        let score = matched * 10 - missing * 3 - extra + exact;
        best = best.max(score);
    }
    if best == i64::MIN { 0 } else { best }
}

/// Breath recordings belonging to one voicebank, with a lazy decoded cache.
pub(crate) struct BreathLibrary {
    selected: Vec<(u8, PathBuf)>,
    cache: Mutex<HashMap<u8, Option<Arc<Vec<f32>>>>>,
}

impl BreathLibrary {
    pub(crate) fn empty() -> Self {
        Self {
            selected: Vec::new(),
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn load(root: &Path, hints: &[String]) -> Self {
        let mut paths = Vec::new();
        collect_wavs(root, 0, &mut paths);
        let mut sets: HashMap<String, BreathSet> = HashMap::new();
        for path in paths {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some((variation, prefix)) = parse_file_breath_stem(stem) else {
                continue;
            };
            let key = prefix.to_ascii_lowercase();
            let set = sets.entry(key).or_insert_with(|| BreathSet {
                prefix_tokens: tokenize(&prefix),
                normalized_prefix: normalize_hint(&prefix),
                files: HashMap::new(),
            });
            set.files.entry(variation).or_insert(path);
        }
        if sets.is_empty() {
            return Self::empty();
        }
        let mut ranked: Vec<(i64, BreathSet)> = sets
            .into_values()
            .map(|set| {
                let score = set_score(&set, hints);
                (score, set)
            })
            .collect();
        ranked.sort_by(|(a_score, a), (b_score, b)| {
            b_score
                .cmp(a_score)
                .then_with(|| b.files.len().cmp(&a.files.len()))
                .then_with(|| a.normalized_prefix.cmp(&b.normalized_prefix))
        });
        let selected = ranked
            .into_iter()
            .next()
            .map(|(_, set)| {
                let mut files: Vec<(u8, PathBuf)> = set.files.into_iter().collect();
                files.sort_by_key(|(variation, _)| *variation);
                files
            })
            .unwrap_or_default();
        Self {
            selected,
            cache: Mutex::new(HashMap::new()),
        }
    }

    fn path_for(&self, variation: u8) -> Option<PathBuf> {
        self.selected
            .iter()
            .find(|(index, _)| *index == variation)
            .map(|(_, path)| path.clone())
            .or_else(|| {
                self.selected
                    .iter()
                    .find(|(index, _)| *index == 1)
                    .map(|(_, path)| path.clone())
            })
            .or_else(|| self.selected.first().map(|(_, path)| path.clone()))
    }

    /// Returns the decoded, trimmed and normalized breath for a variation.
    pub(crate) fn sample(&self, variation: u8) -> Option<Arc<Vec<f32>>> {
        let variation = variation.clamp(1, 5);
        let mut cache = self.cache.lock().ok()?;
        if let Some(cached) = cache.get(&variation) {
            return cached.clone();
        }
        let decoded = self
            .path_for(variation)
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| decode_wav_mono(&bytes))
            .and_then(|samples| trim_and_normalize(&samples))
            .map(Arc::new);
        cache.insert(variation, decoded.clone());
        decoded
    }

    pub(crate) fn has_any(&self) -> bool {
        !self.selected.is_empty()
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

/// Decodes a RIFF/WAVE PCM or IEEE-float file into mono 44.1 kHz samples.
pub(crate) fn decode_wav_mono(bytes: &[u8]) -> Option<Vec<f32>> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut format_tag = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits = 0u16;
    let mut data: Option<&[u8]> = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = read_u32(bytes, pos + 4)? as usize;
        let body = pos + 8;
        let end = body.saturating_add(size).min(bytes.len());
        if id == b"fmt " && end.saturating_sub(body) >= 16 {
            let fmt = &bytes[body..end];
            let mut tag = read_u16(fmt, 0)?;
            channels = read_u16(fmt, 2)?;
            sample_rate = read_u32(fmt, 4)?;
            bits = read_u16(fmt, 14)?;
            if tag == 0xfffe && fmt.len() >= 26 {
                tag = read_u16(fmt, 24)?;
            }
            format_tag = tag;
        } else if id == b"data" {
            data = Some(&bytes[body..end]);
            if format_tag != 0 {
                break;
            }
        }
        let next = body.saturating_add(size).saturating_add(size & 1);
        if next <= pos {
            break;
        }
        pos = next;
    }
    let data = data?;
    if channels == 0 || channels > 16 || sample_rate == 0 || bits == 0 {
        return None;
    }
    let sample_bytes = (bits as usize) / 8;
    if sample_bytes == 0 {
        return None;
    }
    let frame_bytes = sample_bytes.checked_mul(channels as usize)?;
    if frame_bytes == 0 {
        return None;
    }
    let frames = data.len() / frame_bytes;
    if frames == 0 {
        return None;
    }
    let mut mono = Vec::with_capacity(frames);
    for frame in 0..frames {
        let base = frame * frame_bytes;
        let mut sum = 0.0f32;
        for channel in 0..channels as usize {
            let offset = base + channel * sample_bytes;
            let sample = match (format_tag, bits) {
                (1, 8) => {
                    let value = data[offset] as f32;
                    (value - 128.0) / 128.0
                }
                (1, 16) => {
                    let value = i16::from_le_bytes([
                        data[offset],
                        data.get(offset + 1).copied().unwrap_or(0),
                    ]);
                    f32::from(value) / 32768.0
                }
                (1, 24) => {
                    let lo = data[offset] as i32;
                    let mid = data.get(offset + 1).copied().unwrap_or(0) as i32;
                    let hi = data.get(offset + 2).copied().unwrap_or(0) as i32;
                    let value = lo | (mid << 8) | (hi << 16);
                    let signed = (value << 8) >> 8;
                    signed as f32 / 8_388_608.0
                }
                (1, 32) => {
                    let value = i32::from_le_bytes([
                        data[offset],
                        data.get(offset + 1).copied().unwrap_or(0),
                        data.get(offset + 2).copied().unwrap_or(0),
                        data.get(offset + 3).copied().unwrap_or(0),
                    ]);
                    value as f32 / 2_147_483_648.0
                }
                (3, 32) => {
                    let value = read_u32(data, offset)?;
                    f32::from_bits(value)
                }
                (3, 64) => {
                    let lo = read_u32(data, offset)? as u64;
                    let hi = read_u32(data, offset + 4)? as u64;
                    f64::from_bits(lo | (hi << 32)) as f32
                }
                _ => return None,
            };
            if sample.is_finite() {
                sum += sample;
            }
        }
        mono.push(sum / channels as f32);
    }
    if sample_rate == SAMPLE_RATE {
        Some(mono)
    } else {
        Some(resample_linear(&mono, sample_rate, SAMPLE_RATE))
    }
}

fn resample_to_len(samples: &[f32], out_len: usize) -> Vec<f32> {
    if samples.is_empty() || out_len == 0 {
        return Vec::new();
    }
    if samples.len() == out_len {
        return samples.to_vec();
    }
    let ratio = samples.len() as f64 / out_len as f64;
    let mut out = Vec::with_capacity(out_len);
    for index in 0..out_len {
        let src = (index as f64 * ratio).min((samples.len() - 1) as f64);
        let base = src.floor() as usize;
        let frac = (src - src.floor()) as f32;
        let a = samples.get(base).copied().unwrap_or(0.0);
        let b = samples.get(base + 1).copied().unwrap_or(a);
        out.push(a + (b - a) * frac);
    }
    out
}

fn resample_linear(samples: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if samples.is_empty() || from_rate == to_rate {
        return samples.to_vec();
    }
    let out_len = ((samples.len() as u64 * to_rate as u64) as f64 / from_rate as f64).round() as usize;
    resample_to_len(samples, out_len)
}

fn trim_and_normalize(samples: &[f32]) -> Option<Vec<f32>> {
    let peak = samples
        .iter()
        .fold(0.0f32, |acc, sample| acc.max(sample.abs()));
    if peak <= 1e-5 {
        return None;
    }
    let threshold = peak * TRIM_RATIO;
    let first = samples
        .iter()
        .position(|sample| sample.abs() >= threshold)?;
    let last = samples
        .iter()
        .rposition(|sample| sample.abs() >= threshold)?;
    let pre_roll = (PRE_ROLL_SECONDS * SAMPLE_RATE as f32) as usize;
    let post_roll = (POST_ROLL_SECONDS * SAMPLE_RATE as f32) as usize;
    let start = first.saturating_sub(pre_roll);
    let end = last
        .saturating_add(1)
        .saturating_add(post_roll)
        .min(samples.len());
    if end <= start {
        return None;
    }
    let active_len = (last - first + 1).max(1) as f64;
    let mut energy = 0.0f64;
    for sample in &samples[first..=last] {
        energy += f64::from(*sample) * f64::from(*sample);
    }
    let rms = (energy / active_len).sqrt() as f32;
    if rms <= 1e-6 {
        return None;
    }
    let gain = (TARGET_RMS / rms).min(MAX_PEAK / peak);
    let mut out: Vec<f32> = samples[start..end]
        .iter()
        .map(|sample| (sample * gain).clamp(-1.0, 1.0))
        .collect();
    let fade_in = ((last + 1).saturating_sub(first)).min(pre_roll.max(64)) as usize;
    apply_edge_fades(&mut out, fade_in);
    Some(out)
}

fn apply_edge_fades(samples: &mut [f32], fade_len: usize) {
    if samples.is_empty() || fade_len == 0 {
        return;
    }
    let fade = fade_len.min(samples.len() / 2).max(1);
    for index in 0..fade {
        let weight = index as f32 / fade as f32;
        samples[index] *= weight;
        let tail = samples.len() - 1 - index;
        samples[tail] *= weight;
    }
}

fn sample_at(samples: &[f32], index: isize) -> f32 {
    if index < 0 {
        return 0.0;
    }
    samples.get(index as usize).copied().unwrap_or(0.0)
}

/// Fits a breath recording to the breath note duration using WSOLA
/// (waveform-similarity overlap-add), preserving the noise spectrum.
pub(crate) fn fit_to_length(samples: &[f32], target_len: usize) -> Vec<f32> {
    if samples.is_empty() || target_len == 0 {
        return Vec::new();
    }
    if samples.len() == target_len {
        return samples.to_vec();
    }
    if samples.len() < 256 || target_len < 256 {
        return resample_to_len(samples, target_len);
    }
    const WINDOW: usize = 512;
    const HOP: usize = 128;
    const OVERLAP: usize = WINDOW - HOP;
    const RADIUS: isize = 64;
    let ratio = target_len as f64 / samples.len() as f64;
    let analysis_hop = (HOP as f64 / ratio).max(0.25);
    let window: Vec<f32> = (0..WINDOW)
        .map(|index| 0.5 - 0.5 * ((TAU * index as f64) / WINDOW as f64).cos() as f32)
        .collect();
    let mut out = vec![0.0f32; target_len];
    let mut norm = vec![0.0f32; target_len];
    let mut previous_src: Option<isize> = None;
    let mut out_pos = 0usize;
    let mut frame = 0usize;
    while out_pos < target_len {
        let ideal = (frame as f64 * analysis_hop).round() as isize;
        let mut best_src = ideal;
        if let Some(previous) = previous_src {
            let reference = previous + HOP as isize;
            let mut best_corr = f32::NEG_INFINITY;
            let mut found = false;
            for delta in -RADIUS..=RADIUS {
                let candidate = ideal + delta as isize;
                if candidate < 0 {
                    continue;
                }
                let mut dot = 0.0f64;
                let mut candidate_energy = 0.0f64;
                let mut reference_energy = 0.0f64;
                for index in 0..OVERLAP {
                    let a = sample_at(samples, candidate + index as isize);
                    let b = sample_at(samples, reference + index as isize);
                    dot += f64::from(a) * f64::from(b);
                    candidate_energy += f64::from(a) * f64::from(a);
                    reference_energy += f64::from(b) * f64::from(b);
                }
                if candidate_energy <= 1e-12 || reference_energy <= 1e-12 {
                    continue;
                }
                let correlation = (dot / (candidate_energy * reference_energy).sqrt()) as f32;
                if correlation > best_corr {
                    best_corr = correlation;
                    best_src = candidate;
                    found = true;
                }
            }
            if !found {
                best_src = ideal;
            }
        }
        if best_src < 0 {
            best_src = 0;
        }
        let copy_len = (target_len - out_pos).min(WINDOW);
        for index in 0..copy_len {
            let weight = window[index];
            let sample = sample_at(samples, best_src + index as isize);
            out[out_pos + index] += sample * weight;
            norm[out_pos + index] += weight;
        }
        previous_src = Some(best_src);
        out_pos += HOP;
        frame += 1;
    }
    for (sample, weight) in out.iter_mut().zip(norm.iter()) {
        if *weight > 1e-6 {
            *sample /= *weight;
        } else {
            *sample = 0.0;
        }
    }
    let fade = ((SAMPLE_RATE as f32 * 0.004) as usize).min(target_len / 4);
    apply_edge_fades(&mut out, fade);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_pcm16(samples: &[i16], channels: u16, rate: u32) -> Vec<u8> {
        let bits = 16u16;
        let block_align = channels * (bits / 8);
        let byte_rate = rate * u32::from(block_align);
        let data_len = (samples.len() * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&byte_rate.to_le_bytes());
        bytes.extend_from_slice(&block_align.to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn breath_labels_and_file_names() {
        assert_eq!(breath_variation("br"), Some(1));
        assert_eq!(breath_variation("BR3"), Some(3));
        assert_eq!(breath_variation("br05"), Some(5));
        assert_eq!(breath_variation(" 息 "), Some(1));
        assert_eq!(breath_variation("br0"), None);
        assert_eq!(breath_variation("br6"), None);
        assert_eq!(breath_variation("a"), None);
        assert_eq!(
            parse_file_breath_stem("RIN_V4X_Power_br05"),
            Some((5, "RIN_V4X_Power".to_string()))
        );
        assert_eq!(
            parse_file_breath_stem("MIKU_V4_Chinese_br01"),
            Some((1, "MIKU_V4_Chinese".to_string()))
        );
        assert_eq!(parse_file_breath_stem("not_a_breath"), None);
    }

    #[test]
    fn decodes_pcm16_stereo_and_trims_silence() {
        let mut mono = Vec::new();
        let mut stereo = Vec::new();
        for index in 0..4410usize {
            let value = if (800..3600).contains(&index) {
                ((index as f32 * 0.08).sin() * 6000.0) as i16
            } else {
                0
            };
            mono.push(value);
            stereo.push(value);
            stereo.push(value);
        }
        let decoded = decode_wav_mono(&wav_pcm16(&stereo, 2, 44_100)).unwrap();
        assert_eq!(decoded.len(), mono.len());
        let normalized = trim_and_normalize(&decoded).unwrap();
        assert!(normalized.len() < decoded.len());
        assert!(normalized.len() >= 2400);
        let peak = normalized
            .iter()
            .fold(0.0f32, |acc, sample| acc.max(sample.abs()));
        assert!(peak > 0.01 && peak <= MAX_PEAK + 1e-6);
        let rms = (normalized.iter().map(|x| x * x).sum::<f32>() / normalized.len() as f32).sqrt();
        assert!(rms > 0.005);
    }

    #[test]
    fn resamples_and_fits_length() {
        let input: Vec<f32> = (0..4410)
            .map(|index| (index as f32 * 0.06).sin() * 0.1)
            .collect();
        let resampled = resample_linear(&input, 22_050, 44_100);
        assert_eq!(resampled.len(), 8820);
        let stretched = fit_to_length(&input, 7000);
        assert_eq!(stretched.len(), 7000);
        assert!(stretched.iter().all(|sample| sample.is_finite()));
        let compressed = fit_to_length(&input, 2205);
        assert_eq!(compressed.len(), 2205);
        assert!(compressed.iter().all(|sample| sample.is_finite()));
        let rms = (compressed.iter().map(|x| x * x).sum::<f32>() / compressed.len() as f32).sqrt();
        assert!(rms > 0.01);
    }

    #[test]
    fn selects_matching_breath_set() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("v4-breath-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("breaths");
        fs::create_dir_all(&dir).unwrap();
        let wav = wav_pcm16(&[0; 256], 1, 44_100);
        for name in [
            "RIN_V4X_Power_br01.wav",
            "RIN_V4X_Power_br05.wav",
            "RIN_V4X_Warm_br01.wav",
        ] {
            fs::write(dir.join(name), &wav).unwrap();
        }
        let library = BreathLibrary::load(
            &root,
            &[
                "RIN_V4X_Power".to_string(),
                "RIN_V4X_Power".to_string(),
            ],
        );
        assert!(library.has_any());
        assert!(
            library
                .path_for(1)
                .is_some_and(|path| path.ends_with("RIN_V4X_Power_br01.wav"))
        );
        assert!(
            library
                .path_for(5)
                .is_some_and(|path| path.ends_with("RIN_V4X_Power_br05.wav"))
        );
        assert!(
            library
                .path_for(3)
                .is_some_and(|path| path.ends_with("RIN_V4X_Power_br01.wav"))
        );
        assert!(library.sample(1).is_none());
        assert!(BreathLibrary::empty().sample(1).is_none());
        let _ = fs::remove_dir_all(&root);
    }
}

