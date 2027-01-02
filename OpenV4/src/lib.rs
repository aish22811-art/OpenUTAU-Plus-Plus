#![allow(dead_code)]

pub(crate) mod breath;
pub(crate) mod config;
pub(crate) mod dse;
pub(crate) mod formats;
pub(crate) mod render;
pub(crate) mod score;
pub(crate) mod synth;

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use serde::Deserialize;
use serde_json::json;

use crate::formats::ddi_vbank::DdiBank;
use crate::render::events::{build_native_events_flat, make_plan_note, pitch_double_flags};
use crate::render::levels::{build_native_level_curve, scale_from_level};
use crate::render::pitch::build_native_pitch_curve_styled_t_flags;
use crate::render::playback::Caches;
use crate::render::style::DseStyle;
use crate::render::track::render_track;

const BLOCK_SEC: f64 = 256.0 / 44_100.0;
const BLOCK_MS: f64 = 256.0 * 1000.0 / 44_100.0;
const SAMPLE_RATE: c_int = 44_100;
const CHUNK_BLOCKS: usize = 2048;
const PREROLL_BLOCKS: usize = 512;

#[repr(C)]
pub struct OpenV4Output {
    pub samples: *mut f32,
    pub sample_count: usize,
    pub sample_rate: c_int,
    pub info_json: *mut c_char,
}

#[derive(Deserialize)]
struct RenderRequest {
    ddi_path: String,
    ddb_path: String,
    total_blocks: usize,
    notes: Vec<NoteReq>,
    /// Legacy full absolute pitch curve (cents from A4).
    #[serde(default)]
    pitch_curve: Option<Vec<f32>>,
    /// Per-block user pitch deviation in cents added ON TOP of DSE4's natural pitch curve.
    #[serde(default)]
    pitch_delta_curve: Option<Vec<f32>>,
    #[serde(default)]
    dyn_curve: Option<Vec<f32>>,
    #[serde(default)]
    g_curve: Option<Vec<f32>>,
    #[serde(default)]
    c_curve: Option<Vec<f32>>,
    #[serde(default)]
    r_curve: Option<Vec<f32>>,
}

#[derive(Deserialize)]
struct NoteReq {
    start_ms: f64,
    end_ms: f64,
    midi: u8,
    #[serde(default = "default_velocity")]
    velocity: u8,
    phonemes: Vec<String>,
    #[serde(default)]
    accent: Option<f32>,
    #[serde(default)]
    decay: Option<f32>,
    #[serde(default)]
    opening: Option<f32>,
}

fn default_velocity() -> u8 {
    64
}

static BANK_CACHE: OnceLock<Mutex<HashMap<String, Arc<DdiBank>>>> = OnceLock::new();

fn bank_cache() -> &'static Mutex<HashMap<String, Arc<DdiBank>>> {
    BANK_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn load_bank(ddi_path: &str) -> Result<Arc<DdiBank>, String> {
    let stamp = std::fs::metadata(ddi_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = format!("{ddi_path}|{stamp}");
    if let Some(bank) = bank_cache().lock().unwrap().get(&key) {
        return Ok(bank.clone());
    }
    let bank = Arc::new(DdiBank::try_load_ddi_file(ddi_path)?);
    bank_cache().lock().unwrap().insert(key, bank.clone());
    Ok(bank)
}

fn bank_has_phone(bank: &DdiBank, phone: &str) -> bool {
    bank.phonemes.contains_key(phone) || bank.sta.contains_key(phone)
}

fn strip_phone_decoration(phone: &str) -> Option<&str> {
    for sep in ['#', '_'] {
        if let Some((base, suffix)) = phone.rsplit_once(sep)
            && !base.is_empty()
            && !suffix.is_empty()
            && suffix.chars().all(|ch| ch.is_ascii_digit())
        {
            return Some(base);
        }
    }
    None
}

fn default_vowel(bank: &DdiBank) -> String {
    if bank.sta.contains_key("a") {
        return "a".into();
    }
    if let Some(ids) = bank.phoneme_groups.get("Vowels") {
        for id in ids {
            if let Some(name) = bank.phoneme_name(*id)
                && bank.sta.contains_key(name)
            {
                return name.to_owned();
            }
        }
    }
    if let Some((name, _)) = bank.sta.iter().find(|(_, v)| !v.is_empty()) {
        return name.clone();
    }
    "a".into()
}

fn sanitize_phone_rows(bank: &DdiBank, rows: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let p = row.trim();
        if p.is_empty() {
            continue;
        }
        if bank_has_phone(bank, p) {
            out.push(p.to_owned());
            continue;
        }
        if let Some(base) = strip_phone_decoration(p)
            && bank_has_phone(bank, base)
        {
            out.push(base.to_owned());
        }
    }
    if out.is_empty() {
        out.push(default_vowel(bank));
    }
    out
}

fn raw_start_block(start_seconds: f64) -> u32 {
    let ms_i = (start_seconds * 1000.0) as i64;
    let x = (ms_i as f32) * 0.001f32 * SAMPLE_RATE as f32 / 256.0f32;
    let q = (2.0f32 * x + 0.5f32).round_ties_even() as i64;
    (q >> 1).max(0) as u32
}

fn note_length_blocks(start_seconds: f64, end_seconds: f64) -> u32 {
    ((end_seconds - start_seconds) / BLOCK_SEC).floor().max(1.0) as u32
}

fn render_impl(req: &RenderRequest) -> Result<(Vec<f32>, String), String> {
    if !Path::new(&req.ddi_path).is_file() {
        return Err(format!("DDI not found: {}", req.ddi_path));
    }
    if !Path::new(&req.ddb_path).is_file() {
        return Err(format!("DDB not found: {}", req.ddb_path));
    }
    let bank = load_bank(&req.ddi_path)?;
    let mut entries = Vec::with_capacity(req.notes.len());
    for n in &req.notes {
        if n.phonemes.is_empty() || n.end_ms <= n.start_ms {
            continue;
        }
        let start_sec = (n.start_ms / 1000.0).max(0.0);
        let end_sec = (n.end_ms / 1000.0).max(start_sec + BLOCK_SEC);
        let rows = sanitize_phone_rows(&bank, &n.phonemes);
        let mut style = DseStyle::legacy();
        if let Some(acc) = n.accent {
            // OpenUTAU ATK: 0..200 (default 100) -> V4 accent_field: -1..1 (default 0)
            style.accent_field = ((acc / 100.0) - 1.0).clamp(-1.0, 1.0) as f64;
        }
        if let Some(dec) = n.decay {
            // OpenUTAU DEC: 0..100 -> V4 decay_field: 0..0.5
            style.decay_field = (dec.clamp(0.0, 100.0) * 0.005) as f64;
        }
        if let Some(ope) = n.opening {
            // OpenUTAU OPE: 0..127 -> V4 opening_field: 0..1
            style.opening_field = (ope.clamp(0.0, 127.0) / 127.0) as f64;
        }
        entries.push((start_sec, end_sec, n.midi, n.velocity, rows, style));
    }
    entries.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if entries.is_empty() {
        let len = req.total_blocks.max(1) * 256;
        return Ok((vec![0.0; len], json!({ "notes": 0 }).to_string()));
    }

    let mut plan_notes = Vec::with_capacity(entries.len());
    let mut pitch_notes: Vec<(f64, f64, u8, DseStyle)> = Vec::with_capacity(entries.len());
    for (start_sec, end_sec, midi, velocity, rows, style) in &entries {
        let sb = raw_start_block(*start_sec);
        let eb = sb + note_length_blocks(*start_sec, *end_sec);
        let target_cents = (*midi as f32 - 69.0) * 100.0;
        let mut pn = make_plan_note(sb, eb, *midi, *velocity, target_cents, rows.clone());
        pn.style = *style;
        plan_notes.push(pn);
        pitch_notes.push((*start_sec, *end_sec, *midi, *style));
    }

    let last_eb = plan_notes.iter().map(|n| n.eb as usize).max().unwrap_or(1);
    let total_blocks = req.total_blocks.max(last_eb + 32);
    let mut out = vec![0.0f32; (total_blocks + 8) * 256];
    let mut caches = Caches::try_new_with_ddb(&req.ddb_path)?;
    let mut total_events = 0usize;

    let mut chunk_start = 0usize;
    while chunk_start < total_blocks {
        let end = chunk_start + CHUNK_BLOCKS;
        let base = chunk_start.saturating_sub(PREROLL_BLOCKS);
        let pre = chunk_start - base;
        let take = (total_blocks - chunk_start).min(CHUNK_BLOCKS);
        let sel_idx: Vec<usize> = plan_notes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                let sb = n.sb as usize;
                sb >= base && sb < end
            })
            .map(|(i, _)| i)
            .collect();
        if !sel_idx.is_empty() {
            let sel: Vec<_> = sel_idx
                .iter()
                .map(|&i| {
                    let mut q = plan_notes[i].clone();
                    q.sb = q.sb.saturating_sub(base as u32);
                    q.eb = q.eb.saturating_sub(base as u32);
                    q
                })
                .collect();
            let local_max_eb = sel.iter().map(|n| n.eb as usize).max().unwrap_or(0);
            let session_len = (local_max_eb + 220).max(end - base);
            let events = build_native_events_flat(&bank, &sel);
            total_events += events.len();

            // Natural DSE4 pitch curve + optional user delta (matching Freeloid's adapter.rs).
            let pn: Vec<(f64, f64, u8, DseStyle)> = sel_idx
                .iter()
                .map(|&i| {
                    let (s, e, m, style) = pitch_notes[i];
                    let srel = plan_notes[i].sb.saturating_sub(base as u32);
                    let s_ms = ((srel as f64) * BLOCK_MS + 0.5).floor();
                    let dur_ms = ((e - s) * 1000.0).round();
                    (s_ms / 1000.0, (s_ms + dur_ms) / 1000.0, m, style)
                })
                .collect();
            let t_slice = vec![0.5f32; session_len + 16];
            let flags = pitch_double_flags(&bank, &sel);
            let mut pitch_curve = build_native_pitch_curve_styled_t_flags(
                &pn,
                session_len + 8,
                Some(&t_slice),
                Some(&flags),
            );
            if let Some(delta) = req.pitch_delta_curve.as_deref() {
                for local in 0..pitch_curve.len() {
                    if let Some(&d) = delta.get(base + local)
                        && d.is_finite()
                        && d != 0.0
                        && pitch_curve[local].is_finite()
                    {
                        pitch_curve[local] += d;
                    }
                }
            } else if let Some(abs_pc) = req.pitch_curve.as_deref() {
                for local in 0..pitch_curve.len() {
                    if let Some(&v) = abs_pc.get(base + local)
                        && v.is_finite()
                    {
                        pitch_curve[local] = v;
                    }
                }
            }

            // Native note level / envelope curve (was previously missing!).
            let scale_curve: Vec<f32> = build_native_level_curve(&sel, session_len)
                .into_iter()
                .map(scale_from_level)
                .collect();

            let slice_opt = |src: Option<&[f32]>, default: f32| -> Option<Vec<f32>> {
                src.map(|c| {
                    (0..session_len + 16)
                        .map(|i| c.get(base + i).copied().unwrap_or(default))
                        .collect()
                })
            };
            let dyn_slice = slice_opt(req.dyn_curve.as_deref(), 0.5);
            let g_slice = slice_opt(req.g_curve.as_deref(), 0.5);
            let c_slice = slice_opt(req.c_curve.as_deref(), 0.0);
            let r_slice = slice_opt(req.r_curve.as_deref(), 0.5);

            let sam = render_track(
                &bank,
                &mut caches,
                &events,
                session_len,
                false,
                Some(&scale_curve),
                Some(&pitch_curve),
                dyn_slice.as_deref(),
                None,
                g_slice.as_deref(),
                c_slice.as_deref(),
                r_slice.as_deref(),
            );
            let start = pre * 256;
            let n_copy = (take * 256).min(sam.len().saturating_sub(start));
            if n_copy > 0 {
                out[chunk_start * 256..chunk_start * 256 + n_copy]
                    .copy_from_slice(&sam[start..start + n_copy]);
            }
        }
        chunk_start += CHUNK_BLOCKS;
    }

    let info = json!({
        "notes": plan_notes.len(),
        "events": total_events,
        "blocks": total_blocks,
    })
    .to_string();
    Ok((out, info))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn openv4_list_phonemes(
    ddi_path: *const c_char,
    out_json: *mut *mut c_char,
    err: *mut *mut c_char,
) -> c_int {
    if out_json.is_null() {
        return -1;
    }
    unsafe {
        *out_json = std::ptr::null_mut();
        if !err.is_null() {
            *err = std::ptr::null_mut();
        }
    }
    let res = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
        if ddi_path.is_null() {
            return Err("Null DDI path".into());
        }
        let path = unsafe { CStr::from_ptr(ddi_path) }
            .to_str()
            .map_err(|e| e.to_string())?;
        let bank = load_bank(path)?;
        let mut symbols: Vec<String> = bank.phonemes.keys().cloned().collect();
        symbols.sort();
        serde_json::to_string(&symbols).map_err(|e| e.to_string())
    }));
    match res {
        Ok(Ok(json_str)) => {
            unsafe { *out_json = CString::new(json_str).unwrap().into_raw() };
            0
        }
        Ok(Err(msg)) => {
            if !err.is_null() {
                unsafe { *err = CString::new(msg).unwrap_or_default().into_raw() };
            }
            -1
        }
        Err(_) => {
            if !err.is_null() {
                unsafe {
                    *err = CString::new("Unexpected panic in openv4_list_phonemes")
                        .unwrap()
                        .into_raw();
                }
            }
            -1
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn openv4_render(
    request_json: *const c_char,
    out: *mut OpenV4Output,
    err: *mut *mut c_char,
) -> c_int {
    if out.is_null() {
        return -1;
    }
    unsafe {
        std::ptr::write_bytes(out, 0, 1);
        if !err.is_null() {
            *err = std::ptr::null_mut();
        }
    }
    let res = catch_unwind(AssertUnwindSafe(|| -> Result<(Vec<f32>, String), String> {
        if request_json.is_null() {
            return Err("Null request".into());
        }
        let text = unsafe { CStr::from_ptr(request_json) }
            .to_str()
            .map_err(|e| e.to_string())?;
        let req: RenderRequest = serde_json::from_str(text).map_err(|e| e.to_string())?;
        render_impl(&req)
    }));
    match res {
        Ok(Ok((samples, info))) => {
            let mut boxed = samples.into_boxed_slice();
            let ptr = boxed.as_mut_ptr();
            let len = boxed.len();
            std::mem::forget(boxed);
            let info_ptr = CString::new(info).unwrap_or_default().into_raw();
            unsafe {
                (*out).samples = ptr;
                (*out).sample_count = len;
                (*out).sample_rate = SAMPLE_RATE;
                (*out).info_json = info_ptr;
            }
            0
        }
        Ok(Err(msg)) => {
            if !err.is_null() {
                unsafe { *err = CString::new(msg).unwrap_or_default().into_raw() };
            }
            -1
        }
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("Unexpected panic in openv4_native");
            if !err.is_null() {
                unsafe {
                    *err = CString::new(format!("OpenV4 panic: {msg}"))
                        .unwrap_or_default()
                        .into_raw();
                }
            }
            -1
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn openv4_free_output(out: *mut OpenV4Output) {
    if out.is_null() {
        return;
    }
    unsafe {
        let o = &mut *out;
        if !o.samples.is_null() {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                o.samples,
                o.sample_count,
            )));
            o.samples = std::ptr::null_mut();
        }
        if !o.info_json.is_null() {
            drop(CString::from_raw(o.info_json));
            o.info_json = std::ptr::null_mut();
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn openv4_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}
