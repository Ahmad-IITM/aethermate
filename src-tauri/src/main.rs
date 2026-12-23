#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod awareness;
mod capture;
mod llm;
mod memory;
mod models;
mod tts;

use llm::{
    ApiProfile, CompanionIdentity, ProfileStatusSnapshot, TelemetryStore, TestProfileResult,
};
use models::{ModelEntry, ModelPack, Upload2DPackInput};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, ShortcutState};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    groq_api_key: String,
    #[serde(default)]
    api_profiles: Vec<ApiProfile>,
    #[serde(default = "default_routing_mode")]
    routing_mode: String,
    #[serde(default)]
    identities: Vec<CompanionIdentity>,
    #[serde(default = "default_identity_id")]
    active_identity_id: String,
    selected_model: String,
    mode: String,
    fps_cap: u8,
    screenshot_interval: u16,
    master_enabled: bool,
    mic_enabled: bool,
    camera_enabled: bool,
    screen_enabled: bool,
    click_through: bool,
    #[serde(default)]
    layout_locked: bool,
    #[serde(default = "default_avatar_scale")]
    avatar_scale: f32,
    #[serde(default = "default_avatar_quality")]
    avatar_quality: String,
    #[serde(default = "default_true")]
    tts_enabled: bool,
    #[serde(default = "default_true")]
    hover_voice_enabled: bool,
    #[serde(default = "default_idle_volume")]
    idle_voice_volume: u8,
    #[serde(default = "default_true")]
    sfx_enabled: bool,
    #[serde(default = "default_sfx_volume")]
    sfx_volume: u8,
    #[serde(default = "default_true")]
    idle_lines_enabled: bool,
    #[serde(default = "default_idle_lines_interval")]
    idle_lines_interval_sec: u16,
    #[serde(default = "default_idle_line_categories")]
    idle_line_categories: Vec<String>,
    #[serde(default = "default_true")]
    active_app_reactions: bool,
    #[serde(default)]
    pomodoro_enabled: bool,
    #[serde(default = "default_pomodoro_minutes")]
    pomodoro_minutes: u16,
    #[serde(default)]
    dark_glow_mode: bool,
    #[serde(default)]
    music_reactive: bool,
    #[serde(default)]
    taskbar_sit_enabled: bool,
    #[serde(default = "default_true")]
    smart_eco_mode: bool,
    #[serde(default = "default_tts_voice")]
    tts_voice: String,
    #[serde(default = "default_tts_engine")]
    tts_engine: String,
    #[serde(default = "default_tts_mode")]
    tts_mode: String,
    #[serde(default = "default_kokoro_voice")]
    kokoro_voice: String,
    #[serde(default = "default_tts_voice")]
    edge_voice: String,
    #[serde(default)]
    gaming_mode: bool,
    #[serde(default)]
    ollama_autostart: bool,
    #[serde(default)]
    ollama_path: String,
    #[serde(default = "default_tts_vibe")]
    tts_vibe: String,
    #[serde(default)]
    tts_rate: i8,
    #[serde(default)]
    tts_pitch: i8,
    #[serde(default)]
    tts_piper_executable: String,
    #[serde(default)]
    tts_piper_model: String,
    #[serde(default = "default_lip_sensitivity")]
    lip_sync_sensitivity: u8,
    #[serde(default)]
    mouth_delay_ms: i16,
    #[serde(default)]
    proactive_ping: bool,
    #[serde(default = "default_proactive_interval")]
    proactive_interval_minutes: u16,
    #[serde(default)]
    compact_dock: bool,
    #[serde(default = "default_tts_output")]
    tts_output_device: String,
    #[serde(default = "default_mic_device")]
    mic_device_id: String,
    #[serde(default = "default_push_to_talk_key")]
    push_to_talk_key: String,
    #[serde(default = "default_chat_opacity")]
    chat_opacity: u8,
    #[serde(default = "default_avatar_opacity")]
    avatar_opacity: u8,
    #[serde(default = "default_glass_opacity")]
    glass_opacity: u8,
    #[serde(default = "default_glass_blur")]
    glass_blur: u8,
    #[serde(default)]
    continuous_listening: bool,
    #[serde(default = "default_mic_sensitivity")]
    mic_sensitivity: u8,
    #[serde(default = "default_silence_timeout")]
    silence_timeout_ms: u16,
}

fn default_avatar_scale() -> f32 {
    1.0
}
fn default_avatar_quality() -> String {
    "med".into()
}
fn default_true() -> bool {
    true
}
fn default_tts_voice() -> String {
    "en-US-AriaNeural".into()
}
fn default_tts_engine() -> String {
    "edge".into()
}
fn default_tts_mode() -> String {
    "auto".into()
}
fn default_kokoro_voice() -> String {
    "af_heart".into()
}
fn default_tts_vibe() -> String {
    "default".into()
}
fn default_lip_sensitivity() -> u8 {
    100
}
fn default_proactive_interval() -> u16 {
    4
}
fn default_idle_lines_interval() -> u16 {
    30
}
fn default_idle_volume() -> u8 {
    65
}
fn default_sfx_volume() -> u8 {
    55
}
fn default_pomodoro_minutes() -> u16 {
    45
}
fn default_idle_line_categories() -> Vec<String> {
    vec![
        "studying".into(),
        "gaming".into(),
        "encouragement".into(),
        "flirty".into(),
    ]
}
fn default_tts_output() -> String {
    "default".into()
}
fn default_mic_device() -> String {
    "default".into()
}
fn default_push_to_talk_key() -> String {
    "ControlRight".into()
}
fn default_chat_opacity() -> u8 {
    90
}
fn default_avatar_opacity() -> u8 {
    100
}
fn default_glass_opacity() -> u8 {
    90
}
fn default_glass_blur() -> u8 {
    12
}
fn default_mic_sensitivity() -> u8 {
    6
}
fn default_silence_timeout() -> u16 {
    900
}
fn default_routing_mode() -> String {
    "auto".into()
}
fn default_identity_id() -> String {
    "default-companion".into()
}

fn migrate_and_normalize_settings(settings: &mut Settings) {
    // Migrate legacy single Gemini / Groq keys into profiles once
    if settings.api_profiles.is_empty() {
        let mut priority = 1u32;
        if !settings.api_key.trim().is_empty() {
            settings.api_profiles.push(ApiProfile {
                id: "gemini-main".into(),
                label: "Gemini Main".into(),
                provider: "gemini".into(),
                api_key: settings.api_key.trim().to_string(),
                base_url: Some(llm::DEFAULT_GEMINI_BASE.into()),
                model: "gemini-4-hydrogen".into(),
                supports_vision: true,
                thinking_level: Some("low".into()),
                enabled: true,
                priority,
            });
            priority += 1;
        }
        if !settings.groq_api_key.trim().is_empty() {
            settings.api_profiles.push(ApiProfile {
                id: "groq-fast".into(),
                label: "Groq Fast".into(),
                provider: "groq".into(),
                api_key: settings.groq_api_key.trim().to_string(),
                base_url: Some(llm::DEFAULT_GROQ_BASE.into()),
                model: "llama-3.3-70b-versatile".into(),
                supports_vision: false,
                thinking_level: None,
                enabled: true,
                priority,
            });
        }
        settings.api_key.clear();
        settings.groq_api_key.clear();
    }
    if settings.routing_mode.trim().is_empty() {
        settings.routing_mode = default_routing_mode();
    }
    if settings.identities.is_empty() {
        settings.identities = llm::starter_identities();
    }
    if !settings
        .identities
        .iter()
        .any(|id| id.id == settings.active_identity_id)
    {
        settings.active_identity_id = settings.identities[0].id.clone();
    }
    settings.fps_cap = match settings.fps_cap {
        15 => 15,
        60 => 60,
        _ => settings.fps_cap.clamp(10, 60),
    };
    settings.screenshot_interval = settings.screenshot_interval.clamp(10, 20);
    settings.avatar_scale = settings.avatar_scale.clamp(0.5, 1.8);
    if !matches!(
        settings.avatar_quality.as_str(),
        "high" | "med" | "low" | "lowest"
    ) {
        settings.avatar_quality = default_avatar_quality();
    }
    if settings.selected_model == "procedural" {
        settings.selected_model = "default".into();
    }
    if settings.tts_voice.trim().is_empty() {
        settings.tts_voice = default_tts_voice();
    }
    if settings.tts_engine != "edge" && settings.tts_engine != "sapi" && settings.tts_engine != "piper" {
        settings.tts_engine = default_tts_engine();
    }
    if !matches!(
        settings.tts_mode.as_str(),
        "auto" | "kokoro" | "edge" | "sapi" | "piper"
    ) {
        settings.tts_mode = default_tts_mode();
    }
    if settings.kokoro_voice.trim().is_empty() {
        settings.kokoro_voice = default_kokoro_voice();
    }
    if settings.edge_voice.trim().is_empty() {
        settings.edge_voice = default_tts_voice();
    }
    if !matches!(
        settings.tts_vibe.as_str(),
        "default" | "cute" | "calm" | "flirty" | "sultry"
    ) {
        settings.tts_vibe = default_tts_vibe();
    }
    if settings.tts_engine == "edge" && settings.tts_voice == "female" {
        settings.tts_voice = default_tts_voice();
    }
    settings.tts_rate = settings.tts_rate.clamp(-20, 20);
    settings.tts_pitch = settings.tts_pitch.clamp(-20, 20);
    settings.lip_sync_sensitivity = settings.lip_sync_sensitivity.clamp(50, 200);
    settings.mouth_delay_ms = settings.mouth_delay_ms.clamp(-100, 100);
    settings.proactive_interval_minutes = settings.proactive_interval_minutes.clamp(1, 60);
    settings.idle_lines_interval_sec = settings.idle_lines_interval_sec.clamp(10, 300);
    settings.idle_voice_volume = settings.idle_voice_volume.min(100);
    settings.sfx_volume = settings.sfx_volume.min(100);
    settings.pomodoro_minutes = settings.pomodoro_minutes.clamp(5, 120);
    if settings.idle_line_categories.is_empty() {
        settings.idle_line_categories = default_idle_line_categories();
    }
    if settings.tts_output_device.trim().is_empty() {
        settings.tts_output_device = default_tts_output();
    }
    if settings.mic_device_id.trim().is_empty() {
        settings.mic_device_id = default_mic_device();
    }
    settings.push_to_talk_key = parse_push_to_talk_key(&settings.push_to_talk_key)
        .map(|(key, _)| key)
        .unwrap_or_else(|_| default_push_to_talk_key());
    settings.chat_opacity = settings.chat_opacity.clamp(20, 100);
    settings.avatar_opacity = settings.avatar_opacity.clamp(30, 100);
    settings.glass_opacity = settings.glass_opacity.clamp(20, 100);
    settings.glass_blur = settings.glass_blur.min(24);
    settings.mic_sensitivity = settings.mic_sensitivity.clamp(1, 10);
    settings.silence_timeout_ms = settings.silence_timeout_ms.clamp(400, 2000);
}

impl Default for Settings {
    fn default() -> Self {
        let identities = llm::starter_identities();
        let active_identity_id = identities[0].id.clone();
        Self {
            api_key: String::new(),
            groq_api_key: String::new(),
            api_profiles: Vec::new(),
            routing_mode: default_routing_mode(),
            identities,
            active_identity_id,
            selected_model: "default".into(),
            mode: "2d".into(),
            fps_cap: 30,
            screenshot_interval: 15,
            master_enabled: false,
            mic_enabled: false,
            camera_enabled: false,
            screen_enabled: false,
            click_through: false,
            layout_locked: false,
            avatar_scale: 1.0,
            avatar_quality: default_avatar_quality(),
            tts_enabled: true,
            hover_voice_enabled: true,
            idle_voice_volume: default_idle_volume(),
            sfx_enabled: true,
            sfx_volume: default_sfx_volume(),
            idle_lines_enabled: true,
            idle_lines_interval_sec: default_idle_lines_interval(),
            idle_line_categories: default_idle_line_categories(),
            active_app_reactions: true,
            pomodoro_enabled: false,
            pomodoro_minutes: default_pomodoro_minutes(),
            dark_glow_mode: false,
            music_reactive: false,
            taskbar_sit_enabled: false,
            smart_eco_mode: true,
            tts_voice: default_tts_voice(),
            tts_engine: default_tts_engine(),
            tts_mode: default_tts_mode(),
            kokoro_voice: default_kokoro_voice(),
            edge_voice: default_tts_voice(),
            gaming_mode: false,
            ollama_autostart: false,
            ollama_path: String::new(),
            tts_vibe: default_tts_vibe(),
            tts_rate: 0,
            tts_pitch: 0,
            tts_piper_executable: String::new(),
            tts_piper_model: String::new(),
            lip_sync_sensitivity: default_lip_sensitivity(),
            mouth_delay_ms: 0,
            proactive_ping: false,
            proactive_interval_minutes: default_proactive_interval(),
            compact_dock: false,
            tts_output_device: default_tts_output(),
            mic_device_id: default_mic_device(),
            push_to_talk_key: default_push_to_talk_key(),
            chat_opacity: default_chat_opacity(),
            avatar_opacity: default_avatar_opacity(),
            glass_opacity: default_glass_opacity(),
            glass_blur: default_glass_blur(),
            continuous_listening: false,
            mic_sensitivity: default_mic_sensitivity(),
            silence_timeout_ms: default_silence_timeout(),
        }
    }
}

struct AppState {
    settings: Arc<Mutex<Settings>>,
    settings_path: PathBuf,
    models_dir: PathBuf,
    mic: Mutex<capture::MicCapture>,
    camera_gate: Arc<Mutex<()>>,
    telemetry: TelemetryStore,
    memory: Arc<Mutex<memory::MemoryStore>>,
    memory_path: PathBuf,
}

fn persist_settings(state: &AppState, settings: &Settings) -> Result<(), String> {
    persist_settings_from_path(&state.settings_path, settings)
}

fn persist_settings_from_path(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let data = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    fs::write(path, data).map_err(|error| error.to_string())
}

fn load_settings(path: &Path) -> Result<Settings, String> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice::<Settings>(&data)
            .map_err(|error| format!("Could not parse settings file {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(format!(
            "Could not read settings file {}: {error}",
            path.display()
        )),
    }
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    state
        .settings
        .lock()
        .map(|settings| settings.clone())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_memory(identity_id: String, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state
        .memory
        .lock()
        .map(|memory| memory.facts(&identity_id))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn add_memory_fact(
    identity_id: String,
    fact: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let mut memory = state.memory.lock().map_err(|error| error.to_string())?;
    let previous = memory.clone();
    memory.add_fact(&identity_id, &fact)?;
    if let Err(error) = memory.save(&state.memory_path) {
        *memory = previous;
        return Err(error);
    }
    Ok(memory.facts(&identity_id))
}

#[tauri::command]
fn delete_memory_fact(
    identity_id: String,
    index: usize,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let mut memory = state.memory.lock().map_err(|error| error.to_string())?;
    let previous = memory.clone();
    memory.delete_fact(&identity_id, index)?;
    if let Err(error) = memory.save(&state.memory_path) {
        *memory = previous;
        return Err(error);
    }
    Ok(memory.facts(&identity_id))
}

#[tauri::command]
fn clear_memory(identity_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let mut memory = state.memory.lock().map_err(|error| error.to_string())?;
    let previous = memory.clone();
    memory.clear(&identity_id);
    if let Err(error) = memory.save(&state.memory_path) {
        *memory = previous;
        return Err(error);
    }
    Ok(())
}

#[tauri::command]
fn save_settings(
    mut settings: Settings,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    migrate_and_normalize_settings(&mut settings);
    let stop_ollama_for_gaming = settings.gaming_mode;
    let mut current = state.settings.lock().map_err(|error| error.to_string())?;
    let restart_continuous_mic = settings.continuous_listening
        && settings.master_enabled
        && settings.mic_enabled
        && (settings.mic_device_id != current.mic_device_id
            || settings.mic_sensitivity != current.mic_sensitivity);
    persist_settings(&state, &settings)?;
    *current = settings.clone();
    drop(current);
    if stop_ollama_for_gaming {
        shutdown_ollama_if_managed();
    }
    if restart_continuous_mic {
        let mut mic = state.mic.lock().map_err(|error| error.to_string())?;
        mic.discard()?;
        mic.start(
            app.clone(),
            settings.mic_device_id.clone(),
            settings.mic_sensitivity,
            false,
        )?;
        let _ = app.emit("mic-started", ());
    }
    let _ = app.emit("settings-updated", &settings);
    Ok(())
}

fn parse_push_to_talk_key(value: &str) -> Result<(String, u16), String> {
    let key = value.trim().to_ascii_lowercase();
    match key.as_str() {
        "controlright" | "right ctrl" => Ok(("ControlRight".into(), 0xA3)),
        "altright" | "right alt" => Ok(("AltRight".into(), 0xA5)),
        "capslock" | "caps lock" => Ok(("CapsLock".into(), 0x14)),
        "v" | "keyv" => Ok(("KeyV".into(), u16::from(b'V'))),
        value if value.len() == 1 && value.as_bytes()[0].is_ascii_alphabetic() => {
            let letter = value.as_bytes()[0].to_ascii_uppercase();
            Ok((format!("Key{}", letter as char), u16::from(letter)))
        }
        value if value.len() == 1 && value.as_bytes()[0].is_ascii_digit() => {
            let digit = value.as_bytes()[0];
            Ok((char::from(digit).to_string(), u16::from(digit)))
        }
        value if value.starts_with('f') => {
            let number = value[1..]
                .parse::<u8>()
                .map_err(|_| format!("Invalid push-to-talk key: {value}"))?;
            if !(1..=24).contains(&number) {
                return Err(format!("Invalid push-to-talk key: {value}"));
            }
            Ok((format!("F{number}"), 0x70 + u16::from(number - 1)))
        }
        _ => Err(format!("Unsupported push-to-talk key: {value}")),
    }
}

#[tauri::command]
async fn list_tts_voices() -> Result<Vec<tts::TtsVoice>, String> {
    tauri::async_runtime::spawn_blocking(tts::list_voices)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn list_audio_outputs() -> Result<Vec<tts::AudioOutputDevice>, String> {
    tauri::async_runtime::spawn_blocking(tts::list_audio_outputs)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn speak_hover(
    text: String,
    emotion: String,
    volume: Option<u8>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let settings = state
        .settings
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    if !settings.hover_voice_enabled || !settings.tts_enabled {
        return Ok(());
    }
    let (resolved_engine, resolved_voice) = tts::resolve_engine_and_voice(
        &settings.tts_mode,
        settings.gaming_mode,
        &settings.kokoro_voice,
        &settings.edge_voice,
    );
    tts::speak_with_options(
        app,
        text,
        resolved_voice,
        settings.tts_output_device,
        resolved_engine.to_string(),
        emotion,
        settings.tts_vibe,
        settings.tts_rate,
        settings.tts_pitch,
        settings.tts_piper_executable,
        settings.tts_piper_model,
        volume.unwrap_or(settings.idle_voice_volume),
    )
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct KokoroStatus {
    installed: bool,
    dir: String,
    total_mb: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct KokoroProgress {
    file: String,
    pct: u8,
    message: String,
}

fn kokoro_models_dir(state: &AppState) -> PathBuf {
    state.models_dir.join("kokoro")
}

#[tauri::command]
fn kokoro_status(state: State<'_, AppState>) -> KokoroStatus {
    let dir = kokoro_models_dir(&state);
    let m = dir.join("kokoro-v1.0.onnx");
    let v = dir.join("voices-v1.0.bin");
    let m_len = fs::metadata(&m).map(|x| x.len()).unwrap_or(0);
    let v_len = fs::metadata(&v).map(|x| x.len()).unwrap_or(0);
    KokoroStatus {
        installed: m_len > 10_000_000 && v_len > 1_000_000,
        dir: dir.to_string_lossy().into_owned(),
        total_mb: ((m_len + v_len) as f64) / (1024.0 * 1024.0),
    }
}

#[tauri::command]
async fn install_kokoro_models(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<KokoroStatus, String> {
    let dir = kokoro_models_dir(&state);
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create models/kokoro: {e}"))?;

    const FILES: &[(&str, &str)] = &[
        (
            "kokoro-v1.0.onnx",
            "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx",
        ),
        (
            "voices-v1.0.bin",
            "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin",
        ),
    ];

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    for (name, url) in FILES {
        let dest = dir.join(name);
        if dest.is_file() && fs::metadata(&dest).map(|x| x.len()).unwrap_or(0) > 1_000_000 {
            continue;
        }
        let _ = app.emit(
            "kokoro-install-progress",
            KokoroProgress {
                file: (*name).into(),
                pct: 0,
                message: format!("Downloading {name}…"),
            },
        );
        let mut resp = client
            .get(*url)
            .send()
            .await
            .map_err(|e| format!("Download failed for {name}: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Download returned HTTP {} for {name}", resp.status()));
        }
        let total = resp.content_length().unwrap_or(0);
        let tmp = dest.with_extension("part");
        let mut file = fs::File::create(&tmp).map_err(|e| format!("Could not create {name}: {e}"))?;
        let mut downloaded: u64 = 0;
        let mut last_pct: u8 = 255;

        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Stream error for {name}: {e}"))?
        {
            std::io::Write::write_all(&mut file, &chunk)
                .map_err(|e| format!("Write error for {name}: {e}"))?;
            downloaded += chunk.len() as u64;
            if total > 0 {
                let pct = ((downloaded as f64 / total as f64) * 100.0).min(100.0) as u8;
                if pct != last_pct && (pct % 2 == 0 || pct == 100) {
                    last_pct = pct;
                    let _ = app.emit(
                        "kokoro-install-progress",
                        KokoroProgress {
                            file: (*name).into(),
                            pct,
                            message: format!("Downloading {name}… {pct}%"),
                        },
                    );
                }
            }
        }
        drop(file);
        fs::rename(&tmp, &dest).map_err(|e| format!("Could not finalize {name}: {e}"))?;
    }

    let _ = app.emit(
        "kokoro-install-progress",
        KokoroProgress {
            file: "done".into(),
            pct: 100,
            message: "Kokoro-82M installed!".into(),
        },
    );
    Ok(kokoro_status(state))
}

#[tauri::command]
fn set_gaming_mode(
    enabled: bool,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut settings = state.settings.lock().map_err(|error| error.to_string())?;
    if settings.gaming_mode != enabled {
        settings.gaming_mode = enabled;
        persist_settings(&state, &settings)?;
        let snapshot = settings.clone();
        drop(settings);
        if enabled {
            tts::park_kokoro();
            shutdown_ollama_if_managed();
        }
        let _ = app.emit("settings-updated", &snapshot);
    }
    Ok(())
}

#[tauri::command]
fn prewarm_tts(
    lines: Vec<(String, String)>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let settings = state
        .settings
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    if !settings.tts_enabled {
        return Ok(());
    }
    let (resolved_engine, resolved_voice) = tts::resolve_engine_and_voice(
        &settings.tts_mode,
        settings.gaming_mode,
        &settings.kokoro_voice,
        &settings.edge_voice,
    );
    tts::prewarm_lines(
        app,
        lines,
        resolved_voice,
        resolved_engine.to_string(),
        settings.tts_rate,
        settings.tts_pitch,
        settings.tts_piper_executable,
        settings.tts_piper_model,
    );
    Ok(())
}

#[tauri::command]
fn test_tts(
    voice: String,
    output_device: String,
    engine: String,
    rate: i8,
    pitch: i8,
    piper_executable: String,
    piper_model: String,
    tts_mode: Option<String>,
    kokoro_voice: Option<String>,
    gaming_mode: Option<bool>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let (resolved_engine, resolved_voice) = if let Some(mode) = tts_mode {
        tts::resolve_engine_and_voice(
            &mode,
            gaming_mode.unwrap_or(false),
            kokoro_voice.as_deref().unwrap_or("af_heart"),
            &voice,
        )
    } else {
        (
            match engine.as_str() {
                "kokoro" => "kokoro",
                "sapi" => "sapi",
                "piper" => "piper",
                _ => "edge",
            },
            voice,
        )
    };
    tts::speak_with_options(
        app,
        "Hey! This is AetherMate speaking on your selected audio output.".into(),
        resolved_voice,
        output_device,
        resolved_engine.to_string(),
        "neutral".into(),
        "default".into(),
        rate,
        pitch,
        piper_executable,
        piper_model,
        100,
    )
}

#[tauri::command]
fn stop_tts() {
    tts::stop_tts();
}

#[tauri::command]
async fn open_window(label: String, app: tauri::AppHandle) -> Result<(), String> {
    let (title, url, width, height, always_on_top, min_w, min_h) = match label.as_str() {
        "chat" => (
            "AetherMate — Chat",
            "index.html?window=chat",
            390.0,
            480.0,
            true,
            300.0,
            320.0,
        ),
        "settings" => (
            "AetherMate — Settings",
            "index.html?window=settings",
            450.0,
            680.0,
            false,
            360.0,
            440.0,
        ),
        _ => return Err("Unknown window label".into()),
    };

    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.show();
        let _ = existing.unminimize();
        let _ = existing.set_focus();
        return Ok(());
    }

    let builder =
        tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(url.into()))
            .title(title)
            .inner_size(width, height)
            .min_inner_size(min_w, min_h)
            .resizable(true)
            .always_on_top(always_on_top)
            .decorations(true)
            .transparent(false)
            .center();

    builder
        .build()
        .map_err(|error| format!("Could not open {label} window: {error}"))?;
    Ok(())
}

#[tauri::command]
async fn open_context_menu(x: f64, y: f64, app: tauri::AppHandle) -> Result<(), String> {
    const MENU_W: f64 = 224.0;
    const MENU_H: f64 = 416.0;

    // Clamp menu position inside the primary/current monitor bounds so it never clips off-screen
    let (mut target_x, mut target_y) = (x, y);
    if let Some(main_win) = app.get_webview_window("main") {
        if let Ok(Some(monitor)) = main_win.current_monitor() {
            let scale = monitor.scale_factor().max(0.5);
            let mpos = monitor.position();
            let msize = monitor.size();
            let min_x = f64::from(mpos.x) / scale + 4.0;
            let min_y = f64::from(mpos.y) / scale + 4.0;
            let max_x = min_x + f64::from(msize.width) / scale - MENU_W - 8.0;
            let max_y = min_y + f64::from(msize.height) / scale - MENU_H - 8.0;
            target_x = target_x.clamp(min_x, max_x.max(min_x));
            target_y = target_y.clamp(min_y, max_y.max(min_y));
        }
    }

    if let Some(existing) = app.get_webview_window("menu") {
        let _ = existing.set_ignore_cursor_events(false);
        let _ = existing.set_size(tauri::LogicalSize::new(MENU_W, MENU_H));
        let _ = existing.set_position(tauri::LogicalPosition::new(target_x, target_y));
        let _ = existing.show();
        let _ = existing.set_focus();
        let _ = app.emit("menu-opened", ());
        return Ok(());
    }

    tauri::WebviewWindowBuilder::new(&app, "menu", tauri::WebviewUrl::App("index.html?window=menu".into()))
        .title("AetherMate Menu")
        .inner_size(MENU_W, MENU_H)
        .position(target_x, target_y)
        .resizable(false)
        .always_on_top(true)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .skip_taskbar(true)
        .build()
        .map_err(|error| format!("Could not open context menu window: {error}"))?;
    Ok(())
}

#[tauri::command]
fn close_context_menu(app: tauri::AppHandle) {
    if let Some(menu) = app.get_webview_window("menu") {
        let _ = menu.hide();
    }
}

#[tauri::command]
fn get_llm_statuses(state: State<'_, AppState>) -> Result<Vec<ProfileStatusSnapshot>, String> {
    let settings = state.settings.lock().map_err(|error| error.to_string())?;
    Ok(state.telemetry.snapshots(&settings.api_profiles))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OllamaStatus {
    installed: bool,
    running: bool,
    path: String,
    models: Vec<String>,
    managed: bool,
}

static OLLAMA_CHILD: std::sync::OnceLock<Mutex<Option<std::process::Child>>> =
    std::sync::OnceLock::new();

fn ollama_child_slot() -> &'static Mutex<Option<std::process::Child>> {
    OLLAMA_CHILD.get_or_init(|| Mutex::new(None))
}

fn find_ollama_executable(custom_path: &str) -> Option<PathBuf> {
    let custom = custom_path.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(if cfg!(windows) {
                "ollama.exe"
            } else {
                "ollama"
            });
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    #[cfg(windows)]
    {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local_app_data).join("Programs\\Ollama\\ollama.exe"));
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            candidates
                .push(PathBuf::from(profile).join("AppData\\Local\\Programs\\Ollama\\ollama.exe"));
        }
        candidates.extend([
            PathBuf::from(r"C:\Program Files\Ollama\ollama.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Ollama\ollama.exe"),
            PathBuf::from(r"C:\Ollama\ollama.exe"),
            PathBuf::from(r"C:\Programs\Ollama\ollama.exe"),
            PathBuf::from(r"D:\Ollama\ollama.exe"),
            PathBuf::from(r"D:\Program Files\Ollama\ollama.exe"),
            PathBuf::from(r"D:\Program Files (x86)\Ollama\ollama.exe"),
            PathBuf::from(r"D:\Programs\Ollama\ollama.exe"),
        ]);
        for candidate in candidates {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

async fn query_ollama_models() -> Option<Vec<String>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(1400))
        .build()
        .ok()?;
    let resp = client
        .get("http://127.0.0.1:11434/api/tags")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: serde_json::Value = resp.json().await.ok()?;
    let models = val
        .get("models")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    m.get("name")
                        .and_then(|n| n.as_str())
                        .map(|s| s.to_string())
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(models)
}

fn spawn_ollama_serve(custom_path: &str) -> Result<PathBuf, String> {
    let exe = find_ollama_executable(custom_path).ok_or_else(|| {
        "Ollama executable not found on PATH, C:, or D:. Set a custom path in Settings.".to_string()
    })?;

    let mut slot = ollama_child_slot()
        .lock()
        .map_err(|e| format!("Ollama lock failed: {e}"))?;
    if let Some(child) = slot.as_mut() {
        if matches!(child.try_wait(), Ok(None)) {
            return Ok(exe);
        }
        *slot = None;
    }

    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("serve")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW
        cmd.creation_flags(0x0000_4000 | 0x0800_0000);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start {}: {e}", exe.display()))?;
    *slot = Some(child);
    Ok(exe)
}

fn shutdown_ollama_if_managed() {
    if let Ok(mut slot) = ollama_child_slot().lock() {
        if let Some(mut child) = slot.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn is_ollama_managed() -> bool {
    ollama_child_slot()
        .lock()
        .ok()
        .and_then(|mut slot| {
            let alive = slot
                .as_mut()
                .is_some_and(|c| matches!(c.try_wait(), Ok(None)));
            if !alive {
                *slot = None;
            }
            Some(alive)
        })
        .unwrap_or(false)
}

#[tauri::command]
async fn ollama_status(
    custom_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<OllamaStatus, String> {
    let saved_path = state
        .settings
        .lock()
        .map(|s| s.ollama_path.clone())
        .unwrap_or_default();
    let lookup = custom_path
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(saved_path);
    let exe = find_ollama_executable(&lookup);
    let models_opt = query_ollama_models().await;
    Ok(OllamaStatus {
        installed: exe.is_some(),
        running: models_opt.is_some(),
        path: exe
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        models: models_opt.unwrap_or_default(),
        managed: is_ollama_managed(),
    })
}

#[tauri::command]
async fn start_ollama_server(
    custom_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<OllamaStatus, String> {
    if let Some(models) = query_ollama_models().await {
        let saved_path = state
            .settings
            .lock()
            .map(|s| s.ollama_path.clone())
            .unwrap_or_default();
        let lookup = custom_path
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(saved_path);
        let exe = find_ollama_executable(&lookup);
        return Ok(OllamaStatus {
            installed: true,
            running: true,
            path: exe
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            models,
            managed: is_ollama_managed(),
        });
    }

    let saved_path = state
        .settings
        .lock()
        .map(|s| s.ollama_path.clone())
        .unwrap_or_default();
    let lookup = custom_path
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(saved_path);
    let exe = spawn_ollama_serve(&lookup)?;

    // Wait up to ~5s for Ollama's local HTTP API to come online
    let mut models_opt = None;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Some(models) = query_ollama_models().await {
            models_opt = Some(models);
            break;
        }
    }

    Ok(OllamaStatus {
        installed: true,
        running: models_opt.is_some(),
        path: exe.to_string_lossy().to_string(),
        models: models_opt.unwrap_or_default(),
        managed: is_ollama_managed(),
    })
}

#[tauri::command]
fn stop_ollama_server() -> Result<(), String> {
    shutdown_ollama_if_managed();
    Ok(())
}

#[tauri::command]
async fn test_api_profile(
    profile: ApiProfile,
    state: State<'_, AppState>,
) -> Result<TestProfileResult, String> {
    Ok(llm::test_profile(&profile, &state.telemetry).await)
}

#[tauri::command]
async fn fetch_provider_models(profile: ApiProfile) -> Result<Vec<String>, String> {
    llm::fetch_provider_models(&profile).await
}

#[tauri::command]
fn list_models(state: State<'_, AppState>) -> Result<Vec<ModelEntry>, String> {
    models::scan_models(&state.models_dir)
}

#[tauri::command]
fn set_privacy(
    master_enabled: bool,
    mic_enabled: bool,
    camera_enabled: bool,
    screen_enabled: bool,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Settings, String> {
    let mut settings = state.settings.lock().map_err(|error| error.to_string())?;
    let previous = settings.clone();
    let mut updated = settings.clone();
    updated.master_enabled = master_enabled;
    updated.mic_enabled = mic_enabled && master_enabled;
    updated.camera_enabled = camera_enabled && master_enabled;
    updated.screen_enabled = screen_enabled && master_enabled;
    let discard_mic = !updated.master_enabled || !updated.mic_enabled;
    let start_continuous_mic = updated.master_enabled
        && updated.mic_enabled
        && updated.continuous_listening
        && (!previous.master_enabled || !previous.mic_enabled);
    let wait_for_camera = previous.camera_enabled && !updated.camera_enabled;
    persist_settings(&state, &updated)?;
    *settings = updated.clone();
    drop(settings);
    if discard_mic {
        let discard_result = state
            .mic
            .lock()
            .map_err(|error| error.to_string())?
            .discard();
        let _ = app.emit("mic-stopped", ());
        discard_result?;
    } else if start_continuous_mic {
        let start_result = state.mic.lock().map_err(|error| error.to_string())?.start(
            app.clone(),
            updated.mic_device_id.clone(),
            updated.mic_sensitivity,
            false,
        );
        if let Err(error) = start_result {
            let _ = app.emit("mic-error", &error);
            return Err(error);
        }
        let _ = app.emit("mic-started", ());
    }
    if wait_for_camera {
        drop(
            state
                .camera_gate
                .lock()
                .map_err(|error| error.to_string())?,
        );
    }
    let _ = app.emit("settings-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn set_click_through(
    enabled: bool,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let main_win = app
        .get_webview_window("main")
        .ok_or_else(|| "Main companion window not found".to_string())?;
    let mut settings = state.settings.lock().map_err(|error| error.to_string())?;
    let previous = settings.click_through;
    settings.click_through = enabled;
    if let Err(error) = persist_settings(&state, &settings) {
        settings.click_through = previous;
        return Err(error);
    }
    if let Err(error) = main_win.set_ignore_cursor_events(enabled) {
        settings.click_through = previous;
        persist_settings(&state, &settings)?;
        return Err(error.to_string());
    }
    let _ = app.emit("click-through-changed", enabled);
    Ok(())
}

#[tauri::command]
fn start_mic(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let settings = state.settings.lock().map_err(|error| error.to_string())?;
    if !settings.master_enabled || !settings.mic_enabled {
        return Err("Microphone is disabled in privacy settings".into());
    }
    state.mic.lock().map_err(|error| error.to_string())?.start(
        app.clone(),
        settings.mic_device_id.clone(),
        settings.mic_sensitivity,
        !settings.continuous_listening,
    )?;
    let _ = app.emit("mic-started", ());
    Ok(())
}

#[tauri::command]
async fn list_microphones() -> Result<Vec<capture::InputDevice>, String> {
    tauri::async_runtime::spawn_blocking(capture::list_input_devices)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
fn stop_mic(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let result = state.mic.lock().map_err(|error| error.to_string())?.stop();
    let _ = app.emit("mic-stopped", ());
    result
}

#[tauri::command]
fn discard_mic(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let result = state
        .mic
        .lock()
        .map_err(|error| error.to_string())?
        .discard();
    let _ = app.emit("mic-stopped", ());
    result
}

#[tauri::command]
fn set_continuous_listening(
    enabled: bool,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Settings, String> {
    let mut settings = state.settings.lock().map_err(|error| error.to_string())?;
    let mut updated = settings.clone();
    updated.continuous_listening = enabled;
    persist_settings(&state, &updated)?;
    *settings = updated.clone();
    drop(settings);

    if enabled && updated.master_enabled && updated.mic_enabled {
        let result = state.mic.lock().map_err(|error| error.to_string())?.start(
            app.clone(),
            updated.mic_device_id.clone(),
            updated.mic_sensitivity,
            false,
        );
        if let Err(error) = result {
            let mut settings = state.settings.lock().map_err(|error| error.to_string())?;
            let mut reverted = settings.clone();
            reverted.continuous_listening = false;
            persist_settings(&state, &reverted)?;
            *settings = reverted.clone();
            drop(settings);
            let _ = app.emit("mic-error", &error);
            let _ = app.emit("settings-updated", &reverted);
            return Err(error);
        }
        let _ = app.emit("mic-started", ());
    } else if !enabled {
        state
            .mic
            .lock()
            .map_err(|error| error.to_string())?
            .discard()?;
        let _ = app.emit("mic-stopped", ());
    }

    let _ = app.emit("settings-updated", &updated);
    Ok(updated)
}

#[tauri::command]
async fn capture_camera(state: State<'_, AppState>) -> Result<String, String> {
    let settings = Arc::clone(&state.settings);
    let camera_gate = Arc::clone(&state.camera_gate);
    tauri::async_runtime::spawn_blocking(move || {
        let _gate = camera_gate.lock().map_err(|error| error.to_string())?;
        let settings = settings.lock().map_err(|error| error.to_string())?;
        if !settings.master_enabled || !settings.camera_enabled {
            return Err("Camera is disabled in privacy settings".to_string());
        }
        drop(settings);
        capture::capture_camera_jpeg()
            .map(|bytes| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn capture_screen(state: State<'_, AppState>) -> Result<String, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    if !settings.master_enabled || !settings.screen_enabled {
        return Err("Screen observer is disabled in privacy settings".into());
    }
    tauri::async_runtime::spawn_blocking(capture::capture_screen_jpeg)
        .await
        .map_err(|error| error.to_string())?
        .map(|bytes| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatInput {
    text: String,
    #[serde(default)]
    audio_base64: Option<String>,
    #[serde(default)]
    image_base64: Option<String>,
    #[serde(default)]
    screen_context: bool,
}

#[tauri::command]
async fn send_message(
    input: ChatInput,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<llm::CompanionResponse, String> {
    tts::stop_tts();
    let settings = state
        .settings
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    if !settings.master_enabled {
        return Err("AetherMate is switched off".into());
    }
    if input.screen_context && !settings.screen_enabled {
        return Err("Screen observer is disabled in privacy settings".into());
    }
    if input.audio_base64.is_some() && !settings.mic_enabled {
        return Err("Microphone is disabled in privacy settings".into());
    }
    if input.image_base64.is_some() && !input.screen_context && !settings.camera_enabled {
        return Err("Camera is disabled in privacy settings".into());
    }
    let active_identity = settings
        .identities
        .iter()
        .find(|id| id.id == settings.active_identity_id);
    let memory_context = state
        .memory
        .lock()
        .map_err(|error| error.to_string())?
        .prompt_context(&settings.active_identity_id);
    let outcome = llm::route_request(
        &settings.api_profiles,
        &settings.routing_mode,
        active_identity,
        &state.telemetry,
        input.text.trim(),
        input.audio_base64.as_deref(),
        input.image_base64.as_deref(),
        input.screen_context,
        &memory_context,
    )
    .await?;
    let user_memory = if input.text.trim().is_empty() {
        if input.audio_base64.is_some() {
            "Voice interaction"
        } else {
            "Image or observer interaction"
        }
    } else {
        input.text.trim()
    };
    match state.memory.lock() {
        Ok(mut memory) => {
            memory.record_turn(
                &settings.active_identity_id,
                user_memory,
                &outcome.response.reply,
            );
            if let Err(error) = memory.save(&state.memory_path) {
                let _ = app.emit("app-error", error);
            }
        }
        Err(error) => {
            let _ = app.emit("app-error", error.to_string());
        }
    }
    app.emit("companion-response", &outcome.response)
        .map_err(|error| error.to_string())?;
    let _ = app.emit("llm-telemetry", &outcome.telemetry);
    if settings.tts_enabled {
        let (resolved_engine, resolved_voice) = tts::resolve_engine_and_voice(
            &settings.tts_mode,
            settings.gaming_mode,
            &settings.kokoro_voice,
            &settings.edge_voice,
        );
        let _ = tts::speak_with_options(
            app,
            outcome.response.reply.clone(),
            resolved_voice,
            settings.tts_output_device.clone(),
            resolved_engine.to_string(),
            outcome.response.emotion.clone(),
            settings.tts_vibe.clone(),
            settings.tts_rate,
            settings.tts_pitch,
            settings.tts_piper_executable.clone(),
            settings.tts_piper_model.clone(),
            100,
        );
    }
    Ok(outcome.response)
}

#[tauri::command]
fn model_pack(model_id: String, state: State<'_, AppState>) -> Result<Option<ModelPack>, String> {
    models::load_pack(&state.models_dir, &model_id)
}

#[tauri::command]
fn upload_2d_model(
    input: Upload2DPackInput,
    state: State<'_, AppState>,
) -> Result<ModelEntry, String> {
    models::save_2d_pack(&state.models_dir, input)
}

#[tauri::command]
fn upload_vrm_model(
    name: String,
    vrm_base64: String,
    state: State<'_, AppState>,
) -> Result<ModelEntry, String> {
    models::save_vrm_model(&state.models_dir, &name, &vrm_base64)
}

#[tauri::command]
fn read_vrm(model_id: String, state: State<'_, AppState>) -> Result<String, String> {
    let name = model_id
        .strip_prefix("3d:")
        .ok_or("Invalid 3D model identifier")?;
    if name.is_empty()
        || name
            .chars()
            .any(|character| matches!(character, '/' | '\\' | ':'))
        || name == "."
        || name == ".."
    {
        return Err("Invalid model name".into());
    }
    let bytes = fs::read(state.models_dir.join("3d").join(format!("{name}.vrm")))
        .map_err(|error| format!("Could not read VRM model: {error}"))?;
    Ok(base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        bytes,
    ))
}

fn app_data_paths(app: &tauri::AppHandle) -> Result<(PathBuf, PathBuf), String> {
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    let models_dir = if cfg!(debug_assertions) {
        let current_dir = std::env::current_dir().map_err(|error| error.to_string())?;
        let project_root =
            if current_dir.file_name().and_then(|name| name.to_str()) == Some("src-tauri") {
                current_dir.parent().unwrap_or(&current_dir)
            } else {
                &current_dir
            };
        project_root.join("models")
    } else {
        data_dir.join("models")
    };
    Ok((data_dir.join("config.json"), models_dir))
}

fn handle_voice_key_press(app: &tauri::AppHandle) {
    tts::stop_tts();
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let (master, mic_enabled, continuous, device_id, sensitivity) = match state.settings.lock() {
        Ok(s) => (
            s.master_enabled,
            s.mic_enabled,
            s.continuous_listening,
            s.mic_device_id.clone(),
            s.mic_sensitivity,
        ),
        Err(_) => return,
    };
    if !master || !mic_enabled {
        let _ = app.emit(
            "app-error",
            "Enable Companion and Mic in Settings to use push-to-talk",
        );
        return;
    }
    if continuous {
        return;
    }
    if let Ok(mut mic) = state.mic.lock() {
        if let Err(err) = mic.start(app.clone(), device_id, sensitivity, true) {
            let _ = app.emit("mic-error", err);
        } else {
            let _ = app.emit("mic-started", ());
        }
    };
}

fn handle_voice_key_release(app: &tauri::AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let audio_base64 = match state.mic.lock() {
        Ok(mut mic) => match mic.stop() {
            Ok(data) => data,
            Err(_) => {
                let _ = app.emit("mic-stopped", ());
                return;
            }
        },
        Err(_) => return,
    };
    let _ = app.emit("mic-stopped", ());
    if audio_base64.trim().is_empty() {
        return;
    }
    let settings = match state.settings.lock() {
        Ok(s) => s.clone(),
        Err(_) => return,
    };
    if !settings.master_enabled || !settings.mic_enabled {
        return;
    }
    let memory_context = match state.memory.lock() {
        Ok(memory) => memory.prompt_context(&settings.active_identity_id),
        Err(_) => return,
    };
    let telemetry = state.telemetry.clone();
    let app_handle = app.clone();
    let memory_store = Arc::clone(&state.memory);
    let memory_path = state.memory_path.clone();
    tauri::async_runtime::spawn(async move {
        let active_identity = settings
            .identities
            .iter()
            .find(|id| id.id == settings.active_identity_id);
        match llm::route_request(
            &settings.api_profiles,
            &settings.routing_mode,
            active_identity,
            &telemetry,
            "Please listen and reply naturally.",
            Some(&audio_base64),
            None,
            false,
            &memory_context,
        )
        .await
        {
            Ok(outcome) => {
                match memory_store.lock() {
                    Ok(mut memory) => {
                        memory.record_turn(
                            &settings.active_identity_id,
                            "Voice interaction",
                            &outcome.response.reply,
                        );
                        if let Err(error) = memory.save(&memory_path) {
                            let _ = app_handle.emit("app-error", error);
                        }
                    }
                    Err(error) => {
                        let _ = app_handle.emit("app-error", error.to_string());
                    }
                }
                let _ = app_handle.emit("companion-response", &outcome.response);
                let _ = app_handle.emit("llm-telemetry", &outcome.telemetry);
                if settings.tts_enabled {
                    let (resolved_engine, resolved_voice) = tts::resolve_engine_and_voice(
                        &settings.tts_mode,
                        settings.gaming_mode,
                        &settings.kokoro_voice,
                        &settings.edge_voice,
                    );
                    let _ = tts::speak_with_options(
                        app_handle,
                        outcome.response.reply.clone(),
                        resolved_voice,
                        settings.tts_output_device.clone(),
                        resolved_engine.to_string(),
                        outcome.response.emotion.clone(),
                        settings.tts_vibe.clone(),
                        settings.tts_rate,
                        settings.tts_pitch,
                        settings.tts_piper_executable.clone(),
                        settings.tts_piper_model.clone(),
                        100,
                    );
                }
            }
            Err(err) => {
                let _ = app_handle.emit("app-error", err);
            }
        }
    });
}

#[cfg(windows)]
fn start_push_to_talk_listener(app: tauri::AppHandle) -> std::io::Result<()> {
    thread::Builder::new()
        .name("aethermate-ptt".into())
        .spawn(move || {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

            let mut was_down = false;
            loop {
                let key_code = app
                    .try_state::<AppState>()
                    .and_then(|state| {
                        state.settings.lock().ok().and_then(|settings| {
                            parse_push_to_talk_key(&settings.push_to_talk_key).ok()
                        })
                    })
                    .map(|(_, key_code)| key_code);
                let is_down = key_code.is_some_and(|key_code| unsafe {
                    (GetAsyncKeyState(i32::from(key_code)) as u16 & 0x8000) != 0
                });
                if is_down != was_down {
                    if is_down {
                        handle_voice_key_press(&app);
                    } else {
                        handle_voice_key_release(&app);
                    }
                    was_down = is_down;
                }
                thread::sleep(Duration::from_millis(8));
            }
        })
        .map(|_| ())
}

#[cfg(not(windows))]
fn start_push_to_talk_listener(_app: tauri::AppHandle) -> std::io::Result<()> {
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    if shortcut.matches(Modifiers::empty(), Code::F8) {
                        let _ = app.emit("screen-capture-request", ());
                    } else if shortcut.matches(Modifiers::empty(), Code::F9) {
                        let Some(window) = app.get_webview_window("main") else {
                            let _ = app.emit("app-error", "Could not find the AetherMate window");
                            return;
                        };
                        let Some(state) = app.try_state::<AppState>() else {
                            let _ = app.emit("app-error", "Application settings are not ready");
                            return;
                        };
                        match state.settings.lock() {
                            Ok(mut settings) => {
                                let enabled = !settings.click_through;
                                if let Err(error) = window.set_ignore_cursor_events(enabled) {
                                    let _ = app.emit("app-error", error.to_string());
                                    return;
                                }
                                settings.click_through = enabled;
                                match persist_settings(&state, &settings) {
                                    Ok(()) => {
                                        let _ = app.emit("click-through-changed", enabled);
                                    }
                                    Err(error) => {
                                        settings.click_through = !enabled;
                                        let _ = window.set_ignore_cursor_events(!enabled);
                                        let _ = app.emit("app-error", error);
                                    }
                                }
                            }
                            Err(error) => {
                                let _ = app.emit("app-error", error.to_string());
                            }
                        };
                    }
                })
                .build(),
        )
        .setup(|app| {
            let (settings_path, models_dir) =
                app_data_paths(app.handle()).map_err(std::io::Error::other)?;
            let mut settings = load_settings(&settings_path).map_err(std::io::Error::other)?;
            let memory_path = settings_path.with_file_name("memory.json");
            let memory_store =
                memory::MemoryStore::load(&memory_path).map_err(std::io::Error::other)?;
            migrate_and_normalize_settings(&mut settings);
            settings.master_enabled = false;
            settings.mic_enabled = false;
            settings.camera_enabled = false;
            settings.screen_enabled = false;
            settings.click_through = false;
            persist_settings_from_path(&settings_path, &settings).map_err(std::io::Error::other)?;
            fs::create_dir_all(&models_dir)?;
            let warmup_voice = if settings.tts_enabled && settings.tts_engine == "edge" {
                Some(settings.tts_voice.clone())
            } else {
                None
            };
            app.manage(AppState {
                settings: Arc::new(Mutex::new(settings)),
                settings_path,
                models_dir,
                mic: Mutex::new(capture::MicCapture::new()),
                camera_gate: Arc::new(Mutex::new(())),
                telemetry: TelemetryStore::new(),
                memory: Arc::new(Mutex::new(memory_store)),
                memory_path,
            });
            if let Some(voice) = warmup_voice {
                tts::warmup_worker(voice);
            }

            // Build native system tray icon (close hides to tray; Quit exits fully)
            let show_item = MenuItem::with_id(app, "tray-show", "Show / Hide Companion", true, None::<&str>)?;
            let chat_item = MenuItem::with_id(app, "tray-chat", "Open Chat", true, None::<&str>)?;
            let settings_item = MenuItem::with_id(app, "tray-settings", "Open Settings", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "tray-quit", "Quit AetherMate", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &chat_item, &settings_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::with_id("aethermate-tray")
                .menu(&tray_menu)
                .tooltip("AetherMate")
                .show_menu_on_left_click(false)
                .on_menu_event(|app_handle, event| match event.id.as_ref() {
                    "tray-show" => {
                        if let Some(win) = app_handle.get_webview_window("main") {
                            if win.is_visible().unwrap_or(false) {
                                let _ = win.hide();
                            } else {
                                let _ = win.show();
                                let _ = win.unminimize();
                                let _ = win.set_focus();
                            }
                        }
                    }
                    "tray-chat" => {
                        let handle = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = open_window("chat".into(), handle).await;
                        });
                    }
                    "tray-settings" => {
                        let handle = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = open_window("settings".into(), handle).await;
                        });
                    }
                    "tray-quit" => {
                        tts::shutdown_worker();
                        app_handle.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app_handle = tray.app_handle();
                        if let Some(win) = app_handle.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.unminimize();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _ = tray_builder.build(app)?;

            app.global_shortcut().register("F8")?;
            app.global_shortcut().register("F9")?;
            start_push_to_talk_listener(app.handle().clone())?;
            awareness::start_awareness_poller(app.handle().clone());

            // Optionally auto-start local Ollama server in the background without blocking startup
            let (auto_ollama, ollama_custom) = app
                .try_state::<AppState>()
                .and_then(|s| {
                    s.settings.lock().ok().map(|st| {
                        (
                            st.ollama_autostart && !st.gaming_mode,
                            st.ollama_path.clone(),
                        )
                    })
                })
                .unwrap_or((false, String::new()));
            if auto_ollama {
                thread::Builder::new()
                    .name("aethermate-ollama-init".into())
                    .spawn(move || {
                        let already_up = std::net::TcpStream::connect_timeout(
                            &std::net::SocketAddr::from(([127, 0, 0, 1], 11434)),
                            Duration::from_millis(400),
                        )
                        .is_ok();
                        if !already_up {
                            if let Err(err) = spawn_ollama_serve(&ollama_custom) {
                                eprintln!("[Ollama autostart] {err}");
                            }
                        }
                    })
                    .ok();
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main companion window hides it to the system tray; use Tray -> Quit to exit fully.
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            get_memory,
            add_memory_fact,
            delete_memory_fact,
            clear_memory,
            save_settings,
            get_llm_statuses,
            test_api_profile,
            fetch_provider_models,
            list_tts_voices,
            list_audio_outputs,
            list_microphones,
            test_tts,
            speak_hover,
            prewarm_tts,
            set_gaming_mode,
            kokoro_status,
            install_kokoro_models,
            ollama_status,
            start_ollama_server,
            stop_ollama_server,
            stop_tts,
            open_window,
            open_context_menu,
            close_context_menu,
            list_models,
            set_privacy,
            set_click_through,
            start_mic,
            stop_mic,
            discard_mic,
            set_continuous_listening,
            capture_camera,
            capture_screen,
            send_message,
            model_pack,
            upload_2d_model,
            upload_vrm_model,
            read_vrm
        ])
        .build(tauri::generate_context!())
        .expect("error while running AetherMate")
        .run(|_app_handle, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                shutdown_ollama_if_managed();
                tts::shutdown_worker();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{default_push_to_talk_key, parse_push_to_talk_key};

    #[test]
    fn push_to_talk_key_defaults_and_accepts_rebinds() {
        assert_eq!(
            parse_push_to_talk_key(&default_push_to_talk_key())
                .unwrap()
                .0,
            "ControlRight"
        );
        assert_eq!(parse_push_to_talk_key("AltRight").unwrap().0, "AltRight");
        assert_eq!(parse_push_to_talk_key("V").unwrap().0, "KeyV");
        assert_eq!(parse_push_to_talk_key("Caps Lock").unwrap().1, 0x14);
        assert_eq!(parse_push_to_talk_key("F12").unwrap().1, 0x7B);
    }

    #[test]
    fn push_to_talk_key_rejects_invalid_values() {
        assert!(parse_push_to_talk_key("not-a-key").is_err());
    }
}
