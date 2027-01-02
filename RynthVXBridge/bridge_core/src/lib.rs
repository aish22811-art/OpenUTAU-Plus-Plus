use rynthvx::model::{
    Automation, QUARTER,
    pitch::{PitchControl, PitchCurve},
};
use rynthvx::synthesis::{
    duration_models, engine,
    plan::{GlobalBlick, LocalBlick, NoteInput, OwnerInput, TempoMapping, TempoPoint, VoiceInput},
    score::{LyricFrontend, prepare_owner_for_voice},
    settings::{PhonemeVersion, SynthesisSettings, VoiceSelection},
    voice::{VoiceArtwork, VoiceCatalog, VoiceFamily, VoiceInventory},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::ffi::{CStr, CString, c_char, c_int};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

const BLICK_PER_TICK: i64 = QUARTER / 480;
const TARGET_RATE: u32 = 44_100;
const MAX_RENDER_CACHE: usize = 64;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Sv1 = 1,
    Sv2 = 2,
}

#[repr(C)]
pub struct OupOutput {
    pub samples: *mut f32,
    pub sample_count: usize,
    pub channels: c_int,
    pub sample_rate: c_int,
    pub pitch: *mut f32,
    pub pitch_len: usize,
    pub pitch_frame_seconds: f32,
    pub pitch_start_seconds: f32,
    pub voiced: *mut u8,
    pub info_json: *mut c_char,
}

#[derive(Deserialize)]
struct Request {
    action: String,
    #[serde(default, alias = "voicePath")]
    voice_path: String,
    #[serde(default, alias = "t0Tick")]
    t0_tick: i64,
    #[serde(default, alias = "totalSeconds")]
    total_seconds: f64,
    #[serde(default)]
    tempo: Vec<(i64, f64)>,
    #[serde(default)]
    notes: Vec<ReqNote>,
    /// Legacy single continuous pitch curve `(tick_relative_to_t0, midi_pitch)`.
    #[serde(default, alias = "pitchCurve")]
    pitch_curve: Option<Vec<(i64, f64)>>,
    /// Sparse user-edited pitch curve segments `(tick_relative_to_t0, midi_pitch)`.
    /// Uncovered spans remain controlled by the voice's AI pitch model.
    #[serde(default, alias = "pitchCurves")]
    pitch_curves: Option<Vec<Vec<(i64, f64)>>>,
    /// Optional SynthV AI1/AI2 vocal mode (voice color) values in `0.0..=150.0` percent.
    #[serde(default, alias = "vocalModes")]
    vocal_modes: BTreeMap<String, f64>,
    /// Optional parameter automation curves keyed by RynthVX parameter name
    /// (`tension`, `breathiness`, `gender`, `voicing`, `toneShift`, `mouthOpening`, `vocalMode_<Name>`).
    /// Points are `(tick_relative_to_t0, value)`.
    #[serde(default)]
    automation: BTreeMap<String, Vec<(i64, f64)>>,
    /// Optional extra folders searched for shared `.dnni` duration models.
    #[serde(default, alias = "durationDirs")]
    duration_dirs: Vec<String>,
}

#[derive(Deserialize)]
struct ReqNote {
    id: u64,
    onset: i64,
    duration: i64,
    pitch: i32,
    #[serde(default)]
    lyrics: String,
    #[serde(default)]
    phonemes: String,
    #[serde(default = "default_musical_type")]
    musical_type: String,
    #[serde(default)]
    attributes: BTreeMap<String, Value>,
}

fn default_musical_type() -> String {
    "singing".to_owned()
}

#[derive(Clone)]
struct RenderOutput {
    samples: Vec<f32>,
    pitch: Vec<f32>,
    voiced: Vec<u8>,
    pitch_frame_seconds: f32,
    pitch_start_seconds: f32,
    channels: c_int,
    sample_rate: c_int,
    info: String,
}

static VOICE_CACHE: OnceLock<Mutex<HashMap<String, Arc<VoiceInventory>>>> = OnceLock::new();
static LEXICON_CACHE: OnceLock<Mutex<HashMap<(String, String), Arc<LyricFrontend>>>> =
    OnceLock::new();
static RENDER_CACHE: OnceLock<Mutex<Vec<(String, Arc<RenderOutput>)>>> = OnceLock::new();
static VOICE_LOAD_LOCK: Mutex<()> = Mutex::new(());
static SYNTH_LOCK: Mutex<()> = Mutex::new(());

fn voice_cache() -> &'static Mutex<HashMap<String, Arc<VoiceInventory>>> {
    VOICE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lexicon_cache() -> &'static Mutex<HashMap<(String, String), Arc<LyricFrontend>>> {
    LEXICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn render_cache() -> &'static Mutex<Vec<(String, Arc<RenderOutput>)>> {
    RENDER_CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn cache_lookup(key: &str) -> Option<Arc<RenderOutput>> {
    let mut cache = render_cache().lock().unwrap();
    if let Some(pos) = cache.iter().position(|(k, _)| k == key) {
        let item = cache.remove(pos);
        cache.push(item.clone());
        return Some(item.1);
    }
    None
}

fn cache_insert(key: String, value: RenderOutput) -> Arc<RenderOutput> {
    let value = Arc::new(value);
    let mut cache = render_cache().lock().unwrap();
    cache.retain(|(k, _)| k != &key);
    cache.push((key, value.clone()));
    while cache.len() > MAX_RENDER_CACHE {
        cache.remove(0);
    }
    value
}

/// Points rynthvx's resource lookup at the host's directory (which contains `std-resources`).
pub unsafe extern "C" fn oup_set_resources(path: *const c_char) {
    if path.is_null() {
        return;
    }
    if let Ok(text) = unsafe { CStr::from_ptr(path) }.to_str() {
        rynthvx::plugin::set_resource_directory(PathBuf::from(text));
    }
}

pub unsafe extern "C" fn dispatch(
    engine_kind: Engine,
    request: *const c_char,
    out: *mut OupOutput,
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
    let result = match catch_unwind(AssertUnwindSafe(|| -> Result<Arc<RenderOutput>, String> {
        if request.is_null() {
            return Err("Null request".into());
        }
        let text = unsafe { CStr::from_ptr(request) }
            .to_str()
            .map_err(|e| e.to_string())?;
        if text.len() > 32 * 1024 * 1024 {
            return Err("Request exceeds 32 MiB".into());
        }
        let req: Request = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if !req.duration_dirs.is_empty() {
            let dirs = req
                .duration_dirs
                .iter()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .collect();
            duration_models::set_extra_directories(dirs);
        }
        match req.action.as_str() {
            "list" => list(&req),
            "render" => {
                if let Some(cached) = cache_lookup(text) {
                    return Ok(cached);
                }
                let rendered = render_vocal(engine_kind, &req)?;
                Ok(cache_insert(text.to_owned(), rendered))
            }
            other => Err(format!("Unknown action: {other}")),
        }
    })) {
        Ok(res) => res,
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("Unexpected panic inside RynthVX engine");
            Err(format!("RynthVX panic: {msg}"))
        }
    };
    match result {
        Ok(value) => {
            unsafe { fill_output(out, &value) };
            0
        }
        Err(message) => {
            if !err.is_null() {
                let bytes = format!("{{\"error\":{}}}", json!(message));
                unsafe { *err = CString::new(bytes).unwrap().into_raw() };
            }
            -1
        }
    }
}

fn family_label(family: VoiceFamily) -> &'static str {
    match family {
        VoiceFamily::R1Std => "SynthV R1 (STN)",
        VoiceFamily::R2Std => "SynthV R2 (STD)",
        VoiceFamily::Sv1 => "SynthV R2 (AI1)",
        VoiceFamily::Sv2Compatible => "SynthV2 R3 (AI2 Compat)",
        VoiceFamily::Sv2 => "SynthV2 R3 (AI2)",
    }
}

fn resolve_artwork_path(artwork: Option<&VoiceArtwork>) -> Option<String> {
    let art = artwork?;
    if let Some(path) = art.file_path() {
        return Some(path.display().to_string());
    }
    let key = art
        .uri()
        .rsplit('/')
        .next()
        .unwrap_or("art.png")
        .replace(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-' && c != '_', "_");
    let dir = std::env::temp_dir().join("openutau_sv_art");
    let dest = dir.join(key);
    if !dest.is_file() {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&dest, art.bytes()).ok()?;
    }
    Some(dest.display().to_string())
}

/// Fast header-only voice inspection: reads metadata, vocal mode names, and embedded/file artwork
/// WITHOUT calling `inventory.prepare()` or loading neural network weights into memory.
fn list(req: &Request) -> Result<Arc<RenderOutput>, String> {
    let path = Path::new(&req.voice_path);
    if !path.exists() {
        return Err(format!("Voice not found: {}", req.voice_path));
    }

    let info = if let Ok(catalog) = VoiceCatalog::scan(path)
        && let Some(entry) = catalog.entries.into_iter().next()
    {
        let family = entry.family.unwrap_or(VoiceFamily::Sv1);
        let vocal_modes: Vec<String> = if family.is_standard() {
            Vec::new()
        } else {
            entry
                .configuration
                .as_ref()
                .map(|c| c.vocal_mode_names().to_vec())
                .unwrap_or_default()
        };
        let icon_path = resolve_artwork_path(entry.icon.as_ref());
        let portrait_path = resolve_artwork_path(entry.portrait.as_ref());
        let default_language = entry
            .configuration
            .as_ref()
            .map(|c| c.default_language.clone())
            .or_else(|| entry.languages.first().cloned())
            .unwrap_or_default();
        let mut languages: Vec<String> = entry
            .configuration
            .as_ref()
            .map(|c| c.supported_languages.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| entry.languages.clone());
        if !default_language.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case(&default_language)) {
            languages.insert(0, default_language.clone());
        }
        let label = if entry.database_id.starts_with("flat:") {
            "SynthV Flat (AI1)"
        } else {
            family_label(family)
        };
        json!({
            "databaseId": entry.database_id,
            "name": entry.display_name,
            "family": format!("{family:?}"),
            "familyLabel": label,
            "version": entry.revision.to_string(),
            "defaultLanguage": default_language,
            "languages": languages,
            "vocalModes": vocal_modes,
            "iconPath": icon_path,
            "portraitPath": portrait_path,
        })
        .to_string()
    } else {
        // Fallback for standalone files not matched by catalog directory heuristics.
        // Still avoids calling `inventory.prepare()` so startup stays responsive.
        let inventory = load_inventory(&req.voice_path)?;
        let config = inventory
            .configuration
            .as_ref()
            .ok_or("Voice metadata is unavailable")?;
        let vocal_modes: Vec<String> = if config.family.is_standard() {
            Vec::new()
        } else {
            config.vocal_mode_names().to_vec()
        };
        let parent = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
        let icon_path = Some(parent.join("profile.png"))
            .filter(|p| p.is_file())
            .map(|p| p.display().to_string());
        let portrait_path = Some(parent.join("background.png"))
            .filter(|p| p.is_file())
            .map(|p| p.display().to_string());
        let mut languages = config.supported_languages.clone();
        if !config.default_language.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case(&config.default_language)) {
            languages.insert(0, config.default_language.clone());
        }
        let label = if inventory.database_id.starts_with("flat:") {
            "SynthV Flat (AI1)"
        } else {
            family_label(config.family)
        };
        json!({
            "databaseId": inventory.database_id,
            "name": inventory.display_name,
            "family": format!("{:?}", config.family),
            "familyLabel": label,
            "version": config.version.to_string(),
            "defaultLanguage": config.default_language,
            "languages": languages,
            "vocalModes": vocal_modes,
            "iconPath": icon_path,
            "portraitPath": portrait_path,
        })
        .to_string()
    };

    Ok(Arc::new(RenderOutput {
        samples: Vec::new(),
        pitch: Vec::new(),
        voiced: Vec::new(),
        pitch_frame_seconds: 0.0,
        pitch_start_seconds: 0.0,
        channels: 0,
        sample_rate: 0,
        info,
    }))
}

fn load_inventory(path: &str) -> Result<Arc<VoiceInventory>, String> {
    if let Some(inventory) = voice_cache().lock().unwrap().get(path) {
        return Ok(inventory.clone());
    }
    let _guard = VOICE_LOAD_LOCK.lock().unwrap();
    if let Some(inventory) = voice_cache().lock().unwrap().get(path) {
        return Ok(inventory.clone());
    }
    let inventory = Arc::new(VoiceInventory::load(Path::new(path)).map_err(|e| e.to_string())?);
    voice_cache()
        .lock()
        .unwrap()
        .insert(path.to_owned(), inventory.clone());
    Ok(inventory)
}

fn build_single_pitch_curve(samples: &[(i64, f64)], id: &str) -> Option<PitchControl> {
    let mut points: Vec<(i64, f64)> = samples
        .iter()
        .filter(|(_, pitch)| pitch.is_finite())
        .map(|&(tick, pitch)| (tick.saturating_mul(BLICK_PER_TICK), pitch.clamp(0.0, 127.0)))
        .collect();
    points.sort_by_key(|p| p.0);
    points.dedup_by(|later, earlier| {
        if later.0 != earlier.0 {
            return false;
        }
        earlier.1 = later.1;
        true
    });
    if points.len() < 2 {
        return None;
    }
    let pos = points[0].0;
    let base_pitch = points[0].1;
    let rel_points: Vec<(i64, f64)> = points
        .into_iter()
        .map(|(t, p)| (t - pos, p - base_pitch))
        .collect();
    let curve = PitchCurve {
        pos,
        pitch: base_pitch,
        id: id.to_owned(),
        points: rel_points,
        extra: Default::default(),
    };
    curve.valid().then_some(PitchControl::Curve(curve))
}

fn build_pitch_controls(req: &Request) -> Vec<PitchControl> {
    // Prefer sparse user-edited segments so RynthVX preserves AI tuning everywhere else.
    if let Some(segments) = &req.pitch_curves {
        let mut out = Vec::new();
        for (idx, segment) in segments.iter().enumerate() {
            if let Some(control) = build_single_pitch_curve(segment, &(idx + 1).to_string()) {
                out.push(control);
            }
        }
        return out;
    }
    if let Some(samples) = &req.pitch_curve
        && let Some(control) = build_single_pitch_curve(samples, "1")
    {
        return vec![control];
    }
    Vec::new()
}

fn build_automation(req: &Request) -> BTreeMap<String, Automation> {
    let mut out = BTreeMap::new();
    for (key, raw_points) in &req.automation {
        if raw_points.is_empty() {
            continue;
        }
        let mut pts: Vec<(i64, f64)> = raw_points
            .iter()
            .filter(|(_, v)| v.is_finite())
            .map(|&(tick, v)| (tick.max(0).saturating_mul(BLICK_PER_TICK), v))
            .collect();
        pts.sort_by_key(|p| p.0);
        pts.dedup_by(|later, earlier| {
            if later.0 != earlier.0 {
                return false;
            }
            earlier.1 = later.1;
            true
        });
        if pts.is_empty() {
            continue;
        }
        out.insert(
            key.clone(),
            Automation {
                mode: "linear".to_owned(),
                points: pts,
                extra: Default::default(),
            },
        );
    }
    out
}

fn tempo_mapping(req: &Request) -> Result<TempoMapping, String> {
    let mut points: Vec<TempoPoint> = Vec::new();
    for &(tick, bpm) in &req.tempo {
        if !bpm.is_finite() || bpm <= 0.0 {
            return Err("Invalid tempo".into());
        }
        let position = (tick - req.t0_tick)
            .checked_mul(BLICK_PER_TICK)
            .ok_or("Tempo position overflow")?
            .max(0);
        if let Some(last) = points.last_mut() {
            if last.position.0 == position {
                last.bpm = bpm;
            } else if last.position.0 < position {
                points.push(TempoPoint {
                    position: GlobalBlick(position),
                    bpm,
                });
            }
        } else {
            points.push(TempoPoint {
                position: GlobalBlick(position),
                bpm,
            });
        }
    }
    if points.is_empty() {
        points.push(TempoPoint {
            position: GlobalBlick(0),
            bpm: 120.0,
        });
    } else if points[0].position.0 != 0 {
        let bpm = points[0].bpm;
        points.insert(0, TempoPoint {
            position: GlobalBlick(0),
            bpm,
        });
    }
    Ok(TempoMapping {
        origin_seconds: 0.0,
        points,
        extensions: Default::default(),
        event_extensions: Vec::new(),
    })
}

fn render_vocal(engine_kind: Engine, req: &Request) -> Result<RenderOutput, String> {
    let settings = SynthesisSettings::load()?;
    let inventory = load_inventory(&req.voice_path)?;
    let voice = inventory.prepare().map_err(|e| e.to_string())?;
    let config = inventory
        .configuration
        .as_ref()
        .ok_or("Voice metadata is unavailable")?;

    // Enforce that the DLL matches the voice generation.
    let family_ok = match engine_kind {
        Engine::Sv1 => matches!(
            voice.family,
            VoiceFamily::Sv1 | VoiceFamily::R1Std | VoiceFamily::R2Std
        ),
        Engine::Sv2 => matches!(
            voice.family,
            VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible
        ),
    };
    if !family_ok {
        return Err(format!(
            "Voice family {:?} does not match this engine",
            voice.family
        ));
    }

    let flat = inventory.database_id.starts_with("flat:");
    let version = PhonemeVersion::configuration(config, flat)?;
    let phoneme_dir = settings.require_phoneme_directory(version)?;
    let lex_key = (
        phoneme_dir.display().to_string(),
        config.default_language.clone(),
    );
    let lexicon = if let Some(cached) = lexicon_cache().lock().unwrap().get(&lex_key) {
        cached.clone()
    } else {
        let created =
            Arc::new(LyricFrontend::for_voice(&phoneme_dir, config).map_err(|e| e.to_string())?);
        lexicon_cache()
            .lock()
            .unwrap()
            .insert(lex_key, created.clone());
        created
    };
    let tempo = tempo_mapping(req)?;

    let mut notes = Vec::new();
    for n in &req.notes {
        let onset = (n.onset - req.t0_tick)
            .checked_mul(BLICK_PER_TICK)
            .ok_or("Note onset overflow")?;
        notes.push(NoteInput {
            id: n.id,
            onset: LocalBlick(onset),
            duration: n.duration * BLICK_PER_TICK,
            pitch: n.pitch,
            lyrics: n.lyrics.clone(),
            phonemes: n.phonemes.clone(),
            musical_type: n.musical_type.clone(),
            attributes: n.attributes.clone(),
            extensions: Default::default(),
        });
    }

    let pitch_controls = build_pitch_controls(req);
    let automation = build_automation(req);
    let mut instance_options = BTreeMap::new();
    if !voice.family.is_standard() && !req.vocal_modes.is_empty() {
        let mut mode_params = serde_json::Map::new();
        for (name, &value) in &req.vocal_modes {
            if value.is_finite() {
                let clamped = value.clamp(0.0, 150.0);
                mode_params.insert(name.clone(), json!(clamped));
            }
        }
        if !mode_params.is_empty() {
            instance_options.insert(
                "voice".to_owned(),
                json!({ "vocalModeParams": Value::Object(mode_params) }),
            );
        }
    }

    let input = OwnerInput {
        experiments: Default::default(),
        group_id: String::new(),
        content_offset: GlobalBlick(0),
        visible_begin: GlobalBlick(0),
        visible_end: None,
        section_bounds: None,
        pitch_offset: 0,
        notes,
        automation,
        pitch_controls,
        system_pitch_delta: None,
        group_options: Default::default(),
        voice: VoiceInput {
            auto_pronunciation_adjustments: false,
            track_default_is_self: false,
            model_source_identity: None,
            database: json!({}),
            instance_options,
            track_default_database: json!({}),
            track_default_options: Default::default(),
            track_options: Default::default(),
            dictionary: None,
        },
        tempo,
        sample_rate: TARGET_RATE,
        output_options: Default::default(),
        project_options: Default::default(),
    };

    let phrase = prepare_owner_for_voice(&input, &lexicon, &voice).map_err(|e| e.to_string())?;

    let identity = if voice.uses_independent_timing() {
        None
    } else if voice.family.requires_identity() {
        let selection = VoiceSelection {
            database_id: inventory.database_id.clone(),
            revision: config.version.parse()?,
        };
        let per_version = settings
            .voice_duration_key_override(&selection)
            .filter(|entry| entry.enabled);
        if let Some(entry) = per_version {
            Some(entry.value)
        } else if let Some(value) = settings.duration_key_override_for(&selection) {
            Some(value)
        } else {
            Some(
                rynthvx::synthesis::voice::session_identity::saved_identity(
                    &config.name,
                    voice.family.model_version(),
                )
                .map_err(|e| e.to_string())?,
            )
        }
    } else {
        None
    };

    let _guard = SYNTH_LOCK.lock().unwrap();
    let output = rynthvx::synthesis::execution::scope_gru_weights(
        settings.experiments.zero_gru_weights,
        || engine::synthesize(&voice, identity, &phrase, |_| Ok(())),
    )
    .map_err(|e| e.to_string())?;

    let pitch_track = &output.visuals.pitch;
    let pitch: Vec<f32> = pitch_track.values.iter().copied().collect();
    let mut voiced = vec![0u8; pitch.len()];
    for range in &pitch_track.segments {
        for flag in voiced.iter_mut().take(range.end).skip(range.start) {
            *flag = 1;
        }
    }
    let audio = &output.audio;
    let channels = audio.layout().channels() as c_int;
    let raw_samples = to_mono_resampled(audio.samples(), channels as usize, audio.sample_rate());
    // Align sample 0 strictly to t = 0.0 (req.t0_tick = phrase.position - phrase.leading).
    let samples = align_to_origin(raw_samples, audio.start_seconds(), TARGET_RATE);

    Ok(RenderOutput {
        samples,
        pitch,
        voiced,
        pitch_frame_seconds: pitch_track.frame_seconds as f32,
        pitch_start_seconds: pitch_track.start_seconds as f32,
        channels: 1,
        sample_rate: TARGET_RATE as c_int,
        info: json!({
            "engine": format!("{engine_kind:?}"),
            "family": format!("{:?}", voice.family),
            "vocalModes": voice.vocal_modes.clone().unwrap_or_default(),
            "audioStartSeconds": audio.start_seconds(),
            "audioDurationSeconds": audio.duration_seconds(),
            "sourceSampleRate": audio.sample_rate(),
            "sourceChannels": channels,
        })
        .to_string(),
    })
}

fn align_to_origin(samples: Vec<f32>, start_seconds: f64, rate: u32) -> Vec<f32> {
    if !start_seconds.is_finite() || rate == 0 {
        return samples;
    }
    let offset = (start_seconds * f64::from(rate)).round() as isize;
    if offset > 0 {
        let pad = (offset as usize).min(rate as usize * 30);
        let mut out = Vec::with_capacity(pad + samples.len());
        out.resize(pad, 0.0);
        out.extend_from_slice(&samples);
        out
    } else if offset < 0 {
        let drop_n = ((-offset) as usize).min(samples.len());
        samples[drop_n..].to_vec()
    } else {
        samples
    }
}

/// Downmix interleaved PCM to mono at 44.1 kHz using linear interpolation.
fn to_mono_resampled(input: &[f32], channels: usize, rate: u32) -> Vec<f32> {
    if channels == 0 || rate == 0 || input.is_empty() {
        return Vec::new();
    }
    let in_frames = input.len() / channels;
    let out_frames = ((in_frames as f64 * TARGET_RATE as f64 / rate as f64).round() as usize).max(1);
    let mut out = Vec::with_capacity(out_frames);
    let ratio = rate as f64 / TARGET_RATE as f64;
    for i in 0..out_frames {
        let pos = i as f64 * ratio;
        let a = (pos.floor() as usize).min(in_frames - 1);
        let b = (a + 1).min(in_frames - 1);
        let frac = (pos - a as f64) as f32;
        let sample_a = mono_frame(input, a, channels);
        let sample_b = mono_frame(input, b, channels);
        out.push(sample_a + (sample_b - sample_a) * frac);
    }
    out
}

fn mono_frame(input: &[f32], frame: usize, channels: usize) -> f32 {
    let base = frame * channels;
    let mut sum = 0.0;
    for c in 0..channels {
        sum += input[base + c];
    }
    sum / channels as f32
}

unsafe fn fill_output(out: *mut OupOutput, value: &RenderOutput) {
    let mut samples = value.samples.clone().into_boxed_slice();
    let samples_ptr = samples.as_mut_ptr();
    let samples_len = samples.len();
    std::mem::forget(samples);

    let mut pitch = value.pitch.clone().into_boxed_slice();
    let pitch_ptr = pitch.as_mut_ptr();
    let pitch_len = pitch.len();
    std::mem::forget(pitch);

    let mut voiced = value.voiced.clone().into_boxed_slice();
    let voiced_ptr = voiced.as_mut_ptr();
    std::mem::forget(voiced);

    let info = CString::new(value.info.as_str()).unwrap().into_raw();

    unsafe {
        (*out).samples = samples_ptr;
        (*out).sample_count = samples_len;
        (*out).channels = value.channels;
        (*out).sample_rate = value.sample_rate;
        (*out).pitch = pitch_ptr;
        (*out).pitch_len = pitch_len;
        (*out).pitch_frame_seconds = value.pitch_frame_seconds;
        (*out).pitch_start_seconds = value.pitch_start_seconds;
        (*out).voiced = voiced_ptr;
        (*out).info_json = info;
    }
}

pub unsafe extern "C" fn free_output(out: *mut OupOutput) {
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
        if !o.pitch.is_null() {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                o.pitch,
                o.pitch_len,
            )));
            o.pitch = std::ptr::null_mut();
        }
        if !o.voiced.is_null() {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                o.voiced,
                o.pitch_len,
            )));
            o.voiced = std::ptr::null_mut();
        }
        if !o.info_json.is_null() {
            drop(CString::from_raw(o.info_json));
            o.info_json = std::ptr::null_mut();
        }
    }
}

pub unsafe extern "C" fn free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}
