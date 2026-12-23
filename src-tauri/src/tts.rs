use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsVoice {
    pub name: String,
    pub gender: String,
    pub culture: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

struct TtsActivity(AppHandle);
static PLAYBACK_GENERATION: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
struct EdgeWorker {
    child: Child,
    stdin: ChildStdin,
    pending: std::sync::Arc<Mutex<HashMap<u64, std::sync::mpsc::Sender<serde_json::Value>>>>,
}

#[cfg(windows)]
static EDGE_WORKER: OnceLock<Mutex<Option<EdgeWorker>>> = OnceLock::new();
static WORKER_REQ_ID: AtomicU64 = AtomicU64::new(1);
static MEM_CACHE: OnceLock<Mutex<HashMap<String, Vec<u8>>>> = OnceLock::new();
const MEM_CACHE_LIMIT: usize = 48;

pub fn stop_tts() {
    PLAYBACK_GENERATION.fetch_add(1, Ordering::SeqCst);
}

pub fn shutdown_worker() {
    #[cfg(windows)]
    if let Some(mutex) = EDGE_WORKER.get() {
        if let Ok(mut guard) = mutex.lock() {
            if let Some(mut worker) = guard.take() {
                let _ = writeln!(worker.stdin, "{{\"cmd\":\"quit\"}}");
                let _ = worker.stdin.flush();
                let _ = worker.child.kill();
                let _ = worker.child.wait();
            }
        }
    }
}

pub fn warmup_worker(voice: String) {
    #[cfg(windows)]
    thread::Builder::new()
        .name("aethermate-tts-warmup".into())
        .spawn(move || {
            let resolved_voice = match voice.as_str() {
                "female" | "" => "en-US-AriaNeural".to_string(),
                "male" => "en-US-GuyNeural".to_string(),
                other => other.to_string(),
            };
            let req = serde_json::json!({
                "cmd": "warmup",
                "voice": resolved_voice,
            });
            match send_worker_request(req) {
                Ok(resp) => eprintln!("[TTS warmup] {resp}"),
                Err(err) => eprintln!("[TTS warmup unavailable] {err}"),
            }
        })
        .ok();
}

pub fn park_kokoro() {
    #[cfg(windows)]
    if let Some(mutex) = EDGE_WORKER.get() {
        let is_alive = mutex.lock().map(|g| g.is_some()).unwrap_or(false);
        if is_alive {
            thread::spawn(|| {
                let _ = send_worker_request(serde_json::json!({"cmd": "park_kokoro"}));
            });
        }
    }
}

#[cfg(windows)]
fn synthesize_kokoro_wav(
    text: &str,
    voice: &str,
    path: &Path,
    emotion: &str,
    vibe: &str,
    rate: i8,
    kokoro_dir: Option<&Path>,
) -> Result<(), String> {
    let (emo_rate, _, _, _) = line_prosody(vibe, emotion, text);
    let clean_text = sanitize_tts_text(text);
    if clean_text.is_empty() {
        return Err("No speakable text after cleaning symbols/emojis".into());
    }
    let pct = (i16::from(rate) + emo_rate).clamp(-22, 22);
    let speed = (1.0 + f32::from(pct) / 100.0).clamp(0.78, 1.22);
    let mut req = serde_json::json!({
        "cmd": "kokoro",
        "text": clean_text,
        "voice": if voice.trim().is_empty() { "af_heart" } else { voice.trim() },
        "speed": speed,
        "out": path.to_string_lossy(),
    });
    if let Some(dir) = kokoro_dir {
        req["models_dir"] = serde_json::json!(dir.to_string_lossy());
    }
    let val = send_worker_request(req)?;
    if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        let synth_ms = val.get("synth_ms").and_then(|v| v.as_u64()).unwrap_or(0);
        eprintln!("[TTS Kokoro] synth_ms={synth_ms} voice={voice} emotion={emotion} speed={speed:.2}");
        return Ok(());
    }
    let err = val
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("Kokoro-82M synthesis failed")
        .to_string();
    eprintln!("[TTS Kokoro unavailable] {err}");
    Err(err)
}

#[cfg(windows)]
fn send_worker_request(mut req: serde_json::Value) -> Result<serde_json::Value, String> {
    let req_id = WORKER_REQ_ID.fetch_add(1, Ordering::Relaxed);
    req["id"] = serde_json::json!(req_id);
    let (tx, rx) = std::sync::mpsc::channel();

    // Hold the worker mutex ONLY for microseconds to write one JSON line
    let worker_mutex = EDGE_WORKER.get_or_init(|| Mutex::new(None));
    {
        let mut guard = worker_mutex
            .lock()
            .map_err(|_| "Edge worker mutex poisoned".to_string())?;
        let worker = ensure_edge_worker(&mut guard)?;
        if let Ok(mut map) = worker.pending.lock() {
            map.insert(req_id, tx);
        }
        if writeln!(worker.stdin, "{req}").is_err() || worker.stdin.flush().is_err() {
            if let Ok(mut map) = worker.pending.lock() {
                map.remove(&req_id);
            }
            *guard = None;
            return Err("Edge worker pipe closed".into());
        }
    }

    rx.recv_timeout(Duration::from_secs(20))
        .map_err(|_| "Edge TTS timeout".to_string())
}

impl TtsActivity {
    fn start(app: AppHandle) -> Self {
        let _ = app.emit("tts-started", ());
        Self(app)
    }
}

impl Drop for TtsActivity {
    fn drop(&mut self) {
        let _ = self.0.emit("tts-stopped", ());
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsEngineUsedEvent {
    pub engine: String,
    pub voice: String,
    pub fallback_reason: Option<String>,
}

/// Resolve the primary TTS engine & voice from (tts_mode, gaming_mode).
/// - "auto" + normal mode  -> kokoro (falls back to edge -> sapi)
/// - "auto" + gaming mode  -> edge   (falls back to sapi; Kokoro stays parked)
pub fn resolve_engine_and_voice(
    tts_mode: &str,
    gaming_mode: bool,
    kokoro_voice: &str,
    edge_voice: &str,
) -> (&'static str, String) {
    let k_voice = if kokoro_voice.trim().is_empty() {
        "af_heart"
    } else {
        kokoro_voice.trim()
    };
    let e_voice = if edge_voice.trim().is_empty() || edge_voice == "female" {
        "en-US-AriaNeural"
    } else {
        edge_voice.trim()
    };
    match tts_mode {
        "auto" if gaming_mode => ("edge", e_voice.to_string()),
        "auto" => ("kokoro", k_voice.to_string()),
        "kokoro" => ("kokoro", k_voice.to_string()),
        "edge" => ("edge", e_voice.to_string()),
        "piper" => ("piper", String::new()),
        "sapi" => ("sapi", "female".to_string()),
        _ => ("edge", e_voice.to_string()),
    }
}

/// Stable 64-bit FNV-1a hash for TTS cache keys (no extra crate needed).
fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn tts_cache_dir() -> PathBuf {
    if cfg!(debug_assertions) {
        if let Ok(cwd) = std::env::current_dir() {
            let root = if cwd.file_name().and_then(|n| n.to_str()) == Some("src-tauri") {
                cwd.parent().unwrap_or(&cwd)
            } else {
                &cwd
            };
            return root.join("cache").join("tts");
        }
    }
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("com.aethermate.desktop")
        .join("cache")
        .join("tts")
}

fn cache_key_path(engine: &str, voice: &str, emotion: &str, rate: i8, pitch: i8, text: &str) -> PathBuf {
    let raw = format!("{engine}|{voice}|{emotion}|{rate}|{pitch}|{}", text.trim());
    tts_cache_dir().join(format!("{}.wav", fnv1a_hex(&raw)))
}

/// Emotion -> (rate_delta %, pitch_delta Hz, volume_delta %, SSML express-as style).
/// Slows down for calm/sad/sleepy/blush/thinking and speeds up for excited/surprised/happy
/// while staying inside a natural, artifact-free tempo window.
pub fn emotion_prosody(emotion: &str) -> (i16, i16, i16, &'static str) {
    match emotion {
        "happy" => (6, 4, 1, "cheerful"),
        "excited" => (10, 7, 3, "excited"),
        "sad" => (-10, -5, -4, "sad"),
        "blush" => (-6, 3, -1, "affectionate"),
        "flirty" => (-11, -4, -1, "whispering"),
        "encouraging" => (4, 3, 1, "friendly"),
        "surprised" => (9, 8, 2, "cheerful"),
        "wink" => (3, 3, 0, "cheerful"),
        "pout" => (-4, 2, 1, "disgruntled"),
        "angry" => (5, 1, 3, "angry"),
        "sleepy" => (-14, -5, -5, "calm"),
        "thinking" => (-7, -2, -1, "gentle"),
        "calm" => (-8, -3, -3, "calm"),
        _ => (0, 0, 0, "general"),
    }
}

/// Analyze sentence punctuation and tone cues -> (rate_delta %, pitch_delta Hz, volume_delta %).
pub fn sentence_prosody_delta(text: &str) -> (i16, i16, i16) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return (0, 0, 0);
    }
    let lower = trimmed.to_lowercase();
    let mut rate: i16 = 0;
    let mut pitch: i16 = 0;
    let mut volume: i16 = 0;

    let has_multi_bang = trimmed.contains("!!") || trimmed.contains("!?") || trimmed.contains("?!");
    let has_bang = trimmed.contains('!');
    let has_question = trimmed.ends_with('?') || trimmed.contains("? ");
    let has_ellipsis = trimmed.contains("...") || trimmed.contains('…');
    let has_tilde = trimmed.contains('~');

    // Exclamations & high-energy punchlines speed up and brighten.
    if has_multi_bang {
        rate += 6;
        pitch += 3;
        volume += 2;
    } else if has_bang {
        rate += 4;
        pitch += 2;
        volume += 1;
        if trimmed.chars().count() <= 24 {
            rate += 2;
        }
    }

    // All-caps hype word (e.g. "WAIT", "WHOA", "CLUTCH", "NICE") adds a quick burst.
    let has_caps_hype = trimmed
        .split(|c: char| !c.is_alphabetic())
        .any(|w| w.len() >= 3 && w.chars().all(|c| c.is_ascii_uppercase()) && w != "GPU" && w != "API" && w != "TTS");
    if has_caps_hype {
        rate += 2;
        pitch += 1;
    }

    // Genuine questions lift pitch slightly.
    if has_question && !has_multi_bang {
        rate += 1;
        pitch += 3;
    }

    // Trailing ellipsis / playful "~" drawl slows the line down.
    if has_ellipsis {
        rate -= 5;
        pitch -= 1;
        volume -= 1;
    } else if has_tilde {
        rate -= 3;
        pitch += 1;
    }

    // Hesitation / whisper / sleepy lexical cues.
    if lower.contains("yawn") || lower.contains("sleepy") || lower.contains("doze") {
        rate -= 5;
        pitch -= 2;
        volume -= 2;
    } else if lower.contains("shh")
        || lower.contains("i-it")
        || lower.contains("h-hey")
        || lower.contains("hmph")
        || trimmed.starts_with('*')
    {
        rate -= 4;
        volume -= 2;
    }

    (rate.clamp(-10, 8), pitch.clamp(-4, 4), volume.clamp(-5, 4))
}

/// Combined (vibe, emotion, sentence) prosody -> (rate_delta %, pitch_delta Hz, volume_delta %, style).
pub fn line_prosody(vibe: &str, emotion: &str, text: &str) -> (i16, i16, i16, &'static str) {
    let (base_r, base_p, base_v, style) = vibe_and_emotion_prosody(vibe, emotion);
    let (sent_r, sent_p, sent_v) = sentence_prosody_delta(text);
    (
        (base_r + sent_r).clamp(-22, 18),
        (base_p + sent_p).clamp(-14, 14),
        (base_v + sent_v).clamp(-12, 8),
        style,
    )
}

/// Strip emojis, kaomoji, markdown noise, underscores, standalone hyphens,
/// tildes, and stray/duplicate commas so TTS never reads punctuation names aloud.
pub fn sanitize_tts_text(text: &str) -> String {
    let mut s = text.replace('…', "...").replace('—', ", ").replace('–', ", ");
    // Replace smart quotes/apostrophes with plain ASCII
    s = s
        .replace(['\u{2018}', '\u{2019}', '\u{2032}'], "'")
        .replace(['\u{201C}', '\u{201D}'], "\"");

    // Remove kaomoji / parenthesized symbol blocks that contain non-ASCII or symbol-only chars
    let mut no_kaomoji = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '(' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ')') {
                let end = i + 1 + rel_end;
                let inner: String = chars[i + 1..end].iter().collect();
                let has_ascii_word = inner.chars().any(|c| c.is_ascii_alphanumeric());
                let has_non_ascii_symbol = inner
                    .chars()
                    .any(|c| !c.is_ascii() && !c.is_alphabetic() || (c as u32) >= 0x02B0);
                // Drop pure kaomoji like "( •̀ᴗ•́ )و" or "(⁄ ⁄>⁄ ▽ ⁄<⁄ ⁄)"
                if !has_ascii_word || has_non_ascii_symbol {
                    i = end + 1;
                    // Also drop trailing single combining/kaomoji hand char like "و"
                    if i < chars.len() && (chars[i] as u32) == 0x0648 {
                        i += 1;
                    }
                    no_kaomoji.push(' ');
                    continue;
                }
            }
        }
        no_kaomoji.push(chars[i]);
        i += 1;
    }

    // Keep only speakable Latin letters, digits, whitespace, and safe prose punctuation.
    // Strips emojis, dingbats, variation selectors, ZWJ, CJK/symbol kaomoji, tildes, etc.
    let mut filtered = String::with_capacity(no_kaomoji.len());
    for c in no_kaomoji.chars() {
        match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' => filtered.push(c),
            // Accented Latin letters (e.g. café, naïve)
            '\u{00C0}'..='\u{024F}' if c.is_alphabetic() => filtered.push(c),
            '\'' | '.' | '!' | '?' | ',' | ':' | ';' | ' ' | '\t' | '\n' | '\r' => {
                filtered.push(c);
            }
            // Convert underscore, hyphen, slash, pipe, backslash, tilde, brackets, etc. to spaces
            // so TTS pauses naturally instead of saying "underscore", "hyphen", "tilde", etc.
            '_' | '-' | '/' | '\\' | '|' | '~' | '*' | '`' | '#' | '^' | '<' | '>' | '[' | ']'
            | '{' | '}' | '(' | ')' | '+' | '=' | '@' | '&' | '%' => {
                filtered.push(' ');
            }
            // Drop everything else (all emojis, pictographs, dingbats, ZWJ, skin tones, etc.)
            _ => {}
        }
    }

    // Normalize common ASCII emoticons like "> <", ":3", "o o" already partially broken up
    // Collapse whitespace first
    let mut collapsed = String::with_capacity(filtered.len());
    let mut prev_space = false;
    for c in filtered.chars() {
        if c.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(c);
            prev_space = false;
        }
    }

    // Clean punctuation spacing and duplicate commas/marks so TTS never pronounces "comma"
    let mut cleaned = String::with_capacity(collapsed.len());
    for c in collapsed.chars() {
        match c {
            ',' => {
                // Remove space before comma
                while cleaned.ends_with(' ') {
                    cleaned.pop();
                }
                // Skip leading, duplicate, or post-punctuation commas
                let prev = cleaned.chars().last();
                if matches!(prev, None | Some(',') | Some('.') | Some('!') | Some('?') | Some(':') | Some(';')) {
                    continue;
                }
                cleaned.push(',');
            }
            '.' | '!' | '?' => {
                while cleaned.ends_with(' ') || cleaned.ends_with(',') {
                    cleaned.pop();
                }
                // Collapse repeated ! / ? and cap dots at 3 ("...")
                if c == '.' {
                    let dot_run = cleaned.chars().rev().take_while(|&ch| ch == '.').count();
                    if dot_run >= 3 {
                        continue;
                    }
                } else if cleaned.ends_with(c) {
                    continue;
                }
                cleaned.push(c);
            }
            ':' | ';' => {
                while cleaned.ends_with(' ') || cleaned.ends_with(',') {
                    cleaned.pop();
                }
                let prev = cleaned.chars().last();
                if matches!(prev, None | Some(':') | Some(';')) {
                    continue;
                }
                // Skip standalone emoticon colons if not followed by alphanumeric later
                cleaned.push(' ');
            }
            ' ' => {
                if !cleaned.is_empty() && !cleaned.ends_with(' ') {
                    cleaned.push(' ');
                }
            }
            _ => cleaned.push(c),
        }
    }

    // Trim trailing stray commas/spaces/periods-only
    let result = cleaned
        .trim_matches(|c: char| c.is_whitespace() || c == ',' || c == '\'')
        .to_string();

    if !result.chars().any(|c| c.is_alphanumeric()) {
        return String::new();
    }
    result
}

/// Group consecutive sentences into natural chunks up to ~200 chars so Edge Neural
/// handles natural prosody and breath pauses itself instead of over-splitting short lines.
pub fn split_sentences(text: &str) -> Vec<String> {
    const MAX_CHUNK_CHARS: usize = 200;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.chars().count() <= MAX_CHUNK_CHARS {
        return vec![trimmed.to_string()];
    }

    let mut sentences = Vec::new();
    let mut current = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        current.push(ch);
        let is_boundary = ch == '\n' || matches!(ch, '.' | '!' | '?');
        if is_boundary && chars.peek().is_none_or(|c| c.is_whitespace()) {
            let s = current.trim();
            if !s.is_empty() {
                sentences.push(s.to_string());
            }
            current.clear();
        }
    }
    let tail = current.trim();
    if !tail.is_empty() {
        sentences.push(tail.to_string());
    }

    // Group short consecutive sentences up to MAX_CHUNK_CHARS
    let mut grouped = Vec::new();
    let mut buf = String::new();
    for s in sentences {
        let candidate_len = if buf.is_empty() {
            s.chars().count()
        } else {
            buf.chars().count() + 1 + s.chars().count()
        };
        if !buf.is_empty() && candidate_len > MAX_CHUNK_CHARS {
            grouped.push(buf.trim().to_string());
            buf.clear();
        }
        if !buf.is_empty() {
            buf.push(' ');
        }
        buf.push_str(&s);
    }
    if !buf.trim().is_empty() {
        grouped.push(buf.trim().to_string());
    }
    grouped
}

/// Measure amplitude in 10 ms frames and trim leading/trailing silence,
/// preserving ~55 ms of quiet padding on each edge so word starts/ends never clip.
#[cfg(windows)]
fn trim_silence_pcm(samples: &[f32], sample_rate: u32) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let frame_len = (sample_rate as usize / 100).max(1); // 10 ms
    let pad_samples = (sample_rate as usize * 55) / 1000; // 55 ms
    let threshold = 0.012f32;

    let mut first_active: Option<usize> = None;
    let mut last_active: usize = 0;

    for (idx, chunk) in samples.chunks(frame_len).enumerate() {
        let rms = (chunk.iter().map(|v| v * v).sum::<f32>() / chunk.len() as f32).sqrt();
        if rms >= threshold {
            let start = idx * frame_len;
            if first_active.is_none() {
                first_active = Some(start);
            }
            last_active = (start + chunk.len()).min(samples.len());
        }
    }

    let Some(first) = first_active else {
        return samples.to_vec();
    };
    let start = first.saturating_sub(pad_samples);
    let end = (last_active + pad_samples).min(samples.len());
    samples[start..end].to_vec()
}

/// Classify raw Edge Neural TTS errors into crisp, actionable messages.
pub fn classify_edge_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("403") || lower.contains("wsserverhandshakeerror") || lower.contains("sec-ms-gec") {
        return "Edge TTS 403 Handshake — update edge-tts >= 7.3.1 (Sec-MS-GEC v2) or check system clock skew; using SAPI.".into();
    }
    if lower.contains("clock") || lower.contains("date") || lower.contains("invalid token") {
        return "Edge TTS clock skew error — sync Windows time; using SAPI.".into();
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return "Edge TTS timeout — falling back to Windows SAPI.".into();
    }
    if lower.contains("getaddrinfo")
        || lower.contains("name or service not known")
        || lower.contains("connection refused")
        || lower.contains("network is unreachable")
        || lower.contains("clientconnectorerror")
    {
        return "Edge TTS network offline — falling back to Windows SAPI.".into();
    }
    if lower.contains("not found") || lower.contains("no module named") || lower.contains("program not found") {
        return "Edge TTS not installed (pip install edge-tts>=7.3.1); using Windows SAPI.".into();
    }
    let snippet = raw.trim().lines().next().unwrap_or("unknown error");
    format!("Edge TTS error ({snippet}); using Windows SAPI.")
}

#[cfg(windows)]
fn run_powershell_encoded(script: &str) -> Result<std::process::Output, String> {
    let encoded = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    use std::os::windows::process::CommandExt;
    Command::new("powershell.exe")
        .creation_flags(0x0000_4000 | 0x0800_0000)
        .args([
            "-WindowStyle",
            "Hidden",
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
            &encoded,
        ])
        .output()
        .map_err(|error| format!("Could not run PowerShell for TTS: {error}"))
}

pub fn list_voices() -> Vec<TtsVoice> {
    #[cfg(windows)]
    {
        let script = r#"
Add-Type -AssemblyName System.Speech
$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$list = @($s.GetInstalledVoices() | Where-Object { $_.Enabled } | ForEach-Object {
    [PSCustomObject]@{
        name = $_.VoiceInfo.Name
        gender = $_.VoiceInfo.Gender.ToString()
        culture = $_.VoiceInfo.Culture.Name
    }
})
$list | ConvertTo-Json -Compress
"#;
        if let Ok(out) = run_powershell_encoded(script) {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if text.starts_with('[') {
                    if let Ok(voices) = serde_json::from_str::<Vec<VoiceJson>>(&text) {
                        return voices
                            .into_iter()
                            .map(|v| TtsVoice {
                                name: v.name,
                                gender: v.gender,
                                culture: v.culture,
                            })
                            .collect();
                    }
                } else if text.starts_with('{') {
                    if let Ok(v) = serde_json::from_str::<VoiceJson>(&text) {
                        return vec![TtsVoice {
                            name: v.name,
                            gender: v.gender,
                            culture: v.culture,
                        }];
                    }
                }
            }
        }
        Vec::new()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
#[derive(serde::Deserialize)]
struct VoiceJson {
    name: String,
    gender: String,
    culture: String,
}

pub fn list_audio_outputs() -> Vec<AudioOutputDevice> {
    #[cfg(windows)]
    {
        use cpal::traits::{DeviceTrait, HostTrait};
        let host = cpal::default_host();
        let default_name = host.default_output_device().and_then(|d| d.name().ok());
        let mut devices = vec![AudioOutputDevice {
            id: "default".into(),
            name: "System Default".into(),
            is_default: true,
        }];
        if let Ok(iter) = host.output_devices() {
            for dev in iter {
                if let Ok(name) = dev.name() {
                    let is_default = default_name.as_deref() == Some(name.as_str());
                    devices.push(AudioOutputDevice {
                        id: name.clone(),
                        name: if is_default {
                            format!("{name} (Default)")
                        } else {
                            name
                        },
                        is_default,
                    });
                }
            }
        }
        devices
    }
    #[cfg(not(windows))]
    {
        vec![AudioOutputDevice {
            id: "default".into(),
            name: "System Default".into(),
            is_default: true,
        }]
    }
}

#[cfg(windows)]
fn voice_select_ps(voice: &str) -> String {
    let trimmed = voice.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("female") || trimmed.ends_with("Neural") {
        "$f = $s.GetInstalledVoices() | Where-Object { $_.Enabled -and $_.VoiceInfo.Gender -eq 'Female' } | Select-Object -First 1; if ($f) { $s.SelectVoice($f.VoiceInfo.Name) } else { try { $s.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::Female) } catch {} }".to_string()
    } else if trimmed.eq_ignore_ascii_case("male") {
        "try { $s.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::Male) } catch {}"
            .to_string()
    } else {
        let escaped = trimmed.replace('\'', "''");
        format!("try {{ $s.SelectVoice('{escaped}') }} catch {{ try {{ $s.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::Female) }} catch {{}} }}")
    }
}

#[cfg(windows)]
fn synthesize_sapi_wav(text: &str, voice: &str, path: &Path, emotion: &str, rate: i8) -> Result<(), String> {
    let (emo_rate, _, _, _) = line_prosody("default", emotion, text);
    let clean_text = sanitize_tts_text(text);
    if clean_text.is_empty() {
        return Err("No speakable text after cleaning symbols/emojis".into());
    }
    // Map percentage rate into SAPI's -10..10 scale
    let sapi_rate = ((i16::from(rate) + emo_rate) / 4).clamp(-10, 10);
    let safe_text = clean_text.replace('\'', "''");
    let safe_path = path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; {}; $s.Rate = {}; $s.SetOutputToWaveFile('{}'); $s.Speak('{}'); $s.Dispose()",
        voice_select_ps(voice),
        sapi_rate,
        safe_path,
        safe_text
    );
    let output = run_powershell_encoded(&script)?;
    if !output.status.success() {
        return Err("Windows SAPI could not synthesize the reply.".into());
    }
    Ok(())
}

/// Persistent Python worker using `edge_tts` (>= 7.3.1, Sec-MS-GEC v2) + `miniaudio` MP3->WAV decode.
#[cfg(windows)]
const EDGE_WORKER_SCRIPT: &str = r#"
import asyncio, json, sys, wave, time
try:
    import edge_tts
except Exception as exc:
    print(json.dumps({"ok": False, "error": f"No module named edge_tts: {exc}"}), flush=True)
    sys.exit(2)
try:
    import miniaudio
except Exception:
    miniaudio = None

write_lock = asyncio.Lock()

async def send_json(payload):
    async with write_lock:
        print(json.dumps(payload), flush=True)

async def handle_synth(req):
    t0 = time.perf_counter()
    req_id = req.get("id", 0)
    text = req["text"]
    voice = req["voice"]
    rate = req["rate"]
    pitch = req["pitch"]
    volume = req["volume"]
    out = req["out"]
    try:
        communicate = edge_tts.Communicate(text, voice, rate=rate, pitch=pitch, volume=volume)
        audio_bytes = bytearray()
        first_byte_ms = None
        async for chunk in communicate.stream():
            if chunk.get("type") == "audio":
                if first_byte_ms is None:
                    first_byte_ms = int((time.perf_counter() - t0) * 1000)
                audio_bytes.extend(chunk["data"])
        if not audio_bytes:
            raise RuntimeError("Edge TTS returned empty audio stream")
        decode_ms = int((time.perf_counter() - t0) * 1000)
        if miniaudio is not None and not audio_bytes[:4] == b"RIFF":
            decoded = miniaudio.decode(
                bytes(audio_bytes),
                output_format=miniaudio.SampleFormat.SIGNED16,
                nchannels=1,
                sample_rate=24000,
            )
            with wave.open(out, "wb") as wf:
                wf.setnchannels(decoded.nchannels)
                wf.setsampwidth(2)
                wf.setframerate(decoded.sample_rate)
                wf.writeframes(decoded.samples.tobytes())
        else:
            with open(out, "wb") as f:
                f.write(audio_bytes)
        await send_json({
            "id": req_id,
            "ok": True,
            "first_byte_ms": first_byte_ms or 0,
            "decode_ms": decode_ms,
            "synth_ms": int((time.perf_counter() - t0) * 1000),
        })
    except Exception as exc:
        await send_json({"id": req_id, "ok": False, "error": f"{type(exc).__name__}: {exc}"})

async def handle_warmup(req):
    req_id = req.get("id", 0)
    t0 = time.perf_counter()
    try:
        voice = req.get("voice", "en-US-AriaNeural")
        comm = edge_tts.Communicate("hi", voice)
        async for _ in comm.stream():
            break
        await send_json({"id": req_id, "ok": True, "warmup_ms": int((time.perf_counter() - t0) * 1000)})
    except Exception as exc:
        await send_json({"id": req_id, "ok": False, "error": f"{type(exc).__name__}: {exc}"})

_kokoro_instance = None

def _find_kokoro_files(hint_dir=None):
    import os
    candidates = []
    if hint_dir:
        candidates.append(hint_dir)
    candidates.append(os.path.join(os.getcwd(), "models", "kokoro"))
    candidates.append(os.path.join(os.getcwd(), "..", "models", "kokoro"))
    appdata = os.environ.get("APPDATA")
    if appdata:
        candidates.append(os.path.join(appdata, "com.aethermate.desktop", "models", "kokoro"))
    for d in candidates:
        model_p = os.path.join(d, "kokoro-v1.0.onnx")
        voices_p = os.path.join(d, "voices-v1.0.bin")
        if os.path.isfile(model_p) and os.path.isfile(voices_p):
            return model_p, voices_p
    return None, None

def _unload_kokoro():
    global _kokoro_instance
    if _kokoro_instance is not None:
        _kokoro_instance = None
        import gc
        gc.collect()

async def handle_kokoro_synth(req):
    global _kokoro_instance
    req_id = req.get("id", 0)
    t0 = time.perf_counter()
    try:
        try:
            from kokoro_onnx import Kokoro
        except Exception as exc:
            await send_json({"id": req_id, "ok": False, "error": f"kokoro_onnx not installed: {exc}"})
            return
        if _kokoro_instance is None:
            model_p, voices_p = _find_kokoro_files(req.get("models_dir"))
            if not model_p or not voices_p:
                await send_json({"id": req_id, "ok": False, "error": "Kokoro model files (kokoro-v1.0.onnx / voices-v1.0.bin) not found in models/kokoro"})
                return
            _kokoro_instance = Kokoro(model_p, voices_p)
        text = req["text"]
        voice = req.get("voice", "af_heart")
        speed = max(0.75, min(1.25, float(req.get("speed", 1.0))))
        out = req["out"]
        samples, sample_rate = _kokoro_instance.create(text, voice=voice, speed=speed, lang="en-us")
        import array
        pcm16 = array.array("h", (max(-32767, min(32767, int(float(s) * 32767.0))) for s in samples))
        with wave.open(out, "wb") as wf:
            wf.setnchannels(1)
            wf.setsampwidth(2)
            wf.setframerate(int(sample_rate))
            wf.writeframes(pcm16.tobytes())
        await send_json({
            "id": req_id,
            "ok": True,
            "engine": "kokoro",
            "synth_ms": int((time.perf_counter() - t0) * 1000),
        })
    except Exception as exc:
        await send_json({"id": req_id, "ok": False, "error": f"{type(exc).__name__}: {exc}"})

async def main():
    await send_json({"ok": True, "ready": True, "version": getattr(edge_tts, "__version__", "unknown")})
    loop = asyncio.get_running_loop()
    tasks = set()
    while True:
        line = await loop.run_in_executor(None, sys.stdin.readline)
        if not line:
            break
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except Exception as exc:
            await send_json({"ok": False, "error": f"bad json: {exc}"})
            continue
        cmd = req.get("cmd", "synth")
        if cmd == "quit":
            _unload_kokoro()
            break
        if cmd == "park_kokoro":
            _unload_kokoro()
            await send_json({"id": req.get("id", 0), "ok": True, "parked": True})
            continue
        if cmd == "warmup":
            coro = handle_warmup(req)
        elif cmd == "kokoro":
            coro = handle_kokoro_synth(req)
        else:
            coro = handle_synth(req)
        task = asyncio.create_task(coro)
        tasks.add(task)
        task.add_done_callback(tasks.discard)
    if tasks:
        await asyncio.gather(*tasks, return_exceptions=True)

asyncio.run(main())
"#;

#[cfg(windows)]
fn candidate_python_exes() -> Vec<PathBuf> {
    let mut list = Vec::new();
    // 1. Prefer bundled python-runtime next to the executable (self-contained installer/portable build)
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            for rel in [
                "python-runtime\\python.exe",
                "resources\\python-runtime\\python.exe",
                "..\\python-runtime\\python.exe",
            ] {
                let p = dir.join(rel);
                if p.is_file() {
                    list.push(p);
                }
            }
        }
    }
    for explicit in [
        r"D:\python3.12\python.exe",
        r"D:\Python312\python.exe",
        r"D:\Python\python.exe",
    ] {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            list.push(p);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local).join("Python");
        let bin_py = base.join("bin").join("python.exe");
        if bin_py.is_file() {
            list.push(bin_py);
        }
        if let Ok(entries) = fs::read_dir(&base) {
            for entry in entries.flatten() {
                let p = entry.path().join("python.exe");
                if p.is_file() {
                    list.push(p);
                }
            }
        }
    }
    list.push(PathBuf::from("python"));
    list.push(PathBuf::from("py"));
    list
}

#[cfg(windows)]
fn candidate_edge_tts_exes() -> Vec<PathBuf> {
    let mut list = Vec::new();
    for explicit in [
        r"D:\python3.12\Scripts\edge-tts.exe",
        r"D:\Python312\Scripts\edge-tts.exe",
        r"D:\Python\Scripts\edge-tts.exe",
    ] {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            list.push(p);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local).join("Python");
        if let Ok(entries) = fs::read_dir(&base) {
            for entry in entries.flatten() {
                let p = entry.path().join("Scripts").join("edge-tts.exe");
                if p.is_file() {
                    list.push(p);
                }
            }
        }
    }
    list.push(PathBuf::from("edge-tts"));
    list
}

#[cfg(windows)]
fn ensure_edge_worker(guard: &mut Option<EdgeWorker>) -> Result<&mut EdgeWorker, String> {
    let alive = match guard.as_mut() {
        Some(worker) => matches!(worker.child.try_wait(), Ok(None)),
        None => false,
    };
    if alive {
        return Ok(guard.as_mut().expect("worker checked alive"));
    }
    *guard = None;

    let script_path = std::env::temp_dir().join("aethermate_edge_worker.py");
    fs::write(&script_path, EDGE_WORKER_SCRIPT)
        .map_err(|e| format!("Could not write Edge worker script: {e}"))?;

    let mut last_err = String::from("edge-tts not installed");
    for exe in candidate_python_exes() {
        use std::os::windows::process::CommandExt;
        // BELOW_NORMAL_PRIORITY_CLASS (0x4000) | CREATE_NO_WINDOW (0x08000000)
        let spawn = Command::new(&exe)
            .arg(&script_path)
            .creation_flags(0x0000_4000 | 0x0800_0000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match spawn {
            Ok(c) => c,
            Err(e) => {
                last_err = format!("{} not found: {e}", exe.display());
                continue;
            }
        };
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            continue;
        };
        let mut reader = BufReader::new(stdout);
        let mut ready_line = String::new();
        if reader.read_line(&mut ready_line).is_err() {
            let _ = child.kill();
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(ready_line.trim()) else {
            last_err = format!("Edge worker invalid startup from {}: {ready_line}", exe.display());
            let _ = child.kill();
            continue;
        };
        if parsed.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            let pending: std::sync::Arc<
                Mutex<HashMap<u64, std::sync::mpsc::Sender<serde_json::Value>>>,
            > = std::sync::Arc::new(Mutex::new(HashMap::new()));
            let pending_reader = std::sync::Arc::clone(&pending);
            thread::Builder::new()
                .name("aethermate-edge-reader".into())
                .spawn(move || {
                    let mut line = String::new();
                    loop {
                        line.clear();
                        match reader.read_line(&mut line) {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {
                                if let Ok(val) = serde_json::from_str::<serde_json::Value>(line.trim()) {
                                    if let Some(id) = val.get("id").and_then(|v| v.as_u64()) {
                                        if let Ok(mut map) = pending_reader.lock() {
                                            if let Some(tx) = map.remove(&id) {
                                                let _ = tx.send(val);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Ok(mut map) = pending_reader.lock() {
                        map.clear();
                    }
                })
                .ok();
            *guard = Some(EdgeWorker {
                child,
                stdin,
                pending,
            });
            return Ok(guard.as_mut().expect("worker just inserted"));
        }
        last_err = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("edge-tts missing")
            .to_string();
        let _ = child.kill();
    }
    Err(classify_edge_error(&last_err))
}

/// Map (vibe, emotion) -> (rate_delta %, pitch_delta Hz, volume_delta %, SSML express-as style).
/// Kept within a safe natural window so Edge TTS stays steady and never breaks.
pub fn vibe_and_emotion_prosody(vibe: &str, emotion: &str) -> (i16, i16, i16, &'static str) {
    let high_energy = matches!(emotion, "excited" | "surprised" | "angry");
    if (vibe == "flirty" || vibe == "sultry") && !high_energy {
        let base = if vibe == "sultry" { -13 } else { -11 };
        return (base, -5, 0, "whispering");
    }
    if matches!(emotion, "flirty") {
        return (-11, -4, -1, "whispering");
    }
    match vibe {
        "cute" => {
            let (er, ep, ev, s) = emotion_prosody(emotion);
            ((er + 4).clamp(-12, 16), (ep + 4).clamp(-6, 12), (ev + 1).clamp(-8, 6), s)
        }
        "calm" => {
            let (er, ep, ev, s) = emotion_prosody(emotion);
            ((er - 5).clamp(-18, 10), (ep - 2).clamp(-10, 8), (ev - 3).clamp(-10, 4), s)
        }
        _ => emotion_prosody(emotion),
    }
}

/// Lightweight zero-dependency warm/close-mic EQ for Flirty / Sultry presets.
/// `deep_sultry = false`: +2 dB @ 220 Hz, -2 dB @ 6 kHz.
/// `deep_sultry = true`:  +3.5 dB @ 180 Hz, -3.5 dB @ 5.5 kHz + gentle intimate soft-compression.
#[cfg(windows)]
fn apply_warm_eq(samples: &mut [f32], sample_rate: f32, deep_sultry: bool) {
    let apply_biquad = |buf: &mut [f32], b0: f32, b1: f32, b2: f32, a1: f32, a2: f32| {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for s in buf.iter_mut() {
            let x0 = *s;
            let y0 = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            x2 = x1;
            x1 = x0;
            y2 = y1;
            y1 = y0;
            *s = y0.clamp(-1.0, 1.0);
        }
    };
    let shelf = |freq: f32, gain_db: f32, is_high: bool| -> (f32, f32, f32, f32, f32) {
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate.max(8000.0)).min(0.45);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * std::f32::consts::SQRT_2;
        let sa = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = if is_high {
            (
                a * ((a + 1.0) + (a - 1.0) * cos_w0 + sa),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0),
                a * ((a + 1.0) + (a - 1.0) * cos_w0 - sa),
                (a + 1.0) - (a - 1.0) * cos_w0 + sa,
                2.0 * ((a - 1.0) - (a + 1.0) * cos_w0),
                (a + 1.0) - (a - 1.0) * cos_w0 - sa,
            )
        } else {
            (
                a * ((a + 1.0) - (a - 1.0) * cos_w0 + sa),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0),
                a * ((a + 1.0) - (a - 1.0) * cos_w0 - sa),
                (a + 1.0) + (a - 1.0) * cos_w0 + sa,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0),
                (a + 1.0) + (a - 1.0) * cos_w0 - sa,
            )
        };
        (b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0)
    };
    if deep_sultry {
        let (lb0, lb1, lb2, la1, la2) = shelf(180.0, 3.5, false);
        apply_biquad(samples, lb0, lb1, lb2, la1, la2);
        let (hb0, hb1, hb2, ha1, ha2) = shelf(5500.0, -3.5, true);
        apply_biquad(samples, hb0, hb1, hb2, ha1, ha2);
        // Gentle close-mic soft-saturation / leveling for smooth intimate tone
        for s in samples.iter_mut() {
            *s = (*s * 1.18).tanh() * 0.92;
        }
    } else {
        let (lb0, lb1, lb2, la1, la2) = shelf(220.0, 2.0, false);
        apply_biquad(samples, lb0, lb1, lb2, la1, la2);
        let (hb0, hb1, hb2, ha1, ha2) = shelf(6000.0, -2.0, true);
        apply_biquad(samples, hb0, hb1, hb2, ha1, ha2);
    }
}

#[cfg(windows)]
fn synthesize_edge_wav(
    text: &str,
    voice: &str,
    path: &Path,
    emotion: &str,
    vibe: &str,
    rate: i8,
    pitch: i8,
) -> Result<(), String> {
    let (emotion_rate, emotion_pitch, emotion_volume, _style) = line_prosody(vibe, emotion, text);
    let clean_text = sanitize_tts_text(text);
    if clean_text.is_empty() {
        return Err("No speakable text after cleaning symbols/emojis".into());
    }
    // Bounded tempo (-22%..+18%) gives clear slow/fast emotion contrast while keeping Edge TTS steady
    let rate_val = (i16::from(rate) + emotion_rate).clamp(-22, 18);
    let pitch_val = (i16::from(pitch) * 2 + emotion_pitch).clamp(-14, 14);
    let volume_val = emotion_volume.clamp(-20, 15);
    eprintln!(
        "[TTS prosody] emotion={emotion} vibe={vibe} rate={rate_val:+}% pitch={pitch_val:+}Hz vol={volume_val:+}%"
    );
    let resolved_voice = match voice {
        "female" | "" => "en-US-AriaNeural",
        "male" => "en-US-GuyNeural",
        other => other,
    };

    // 1. Send to multiplexed persistent Python worker (non-blocking across parallel chunks!)
    let t_req = Instant::now();
    let req = serde_json::json!({
        "cmd": "synth",
        "text": clean_text,
        "voice": resolved_voice,
        "rate": format!("{rate_val:+}%"),
        "pitch": format!("{pitch_val:+}Hz"),
        "volume": format!("{volume_val:+}%"),
        "out": path.to_string_lossy(),
    });
    match send_worker_request(req) {
        Ok(val) => {
            if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                let fb = val.get("first_byte_ms").and_then(|v| v.as_u64()).unwrap_or(0);
                let dec = val.get("decode_ms").and_then(|v| v.as_u64()).unwrap_or(0);
                eprintln!(
                    "[TTS timing] first_byte={}ms decode_start={}ms total_synth={}ms",
                    fb,
                    dec,
                    t_req.elapsed().as_millis()
                );
                return Ok(());
            }
            if let Some(err) = val.get("error").and_then(|v| v.as_str()) {
                let classified = classify_edge_error(err);
                eprintln!("[TTS Edge worker error] {err} -> {classified}");
                return Err(classified);
            }
        }
        Err(err) => {
            eprintln!("[TTS Edge worker unavailable] {err}");
        }
    }

    // 2. Fallback to `python -m edge_tts` / `py -m edge_tts` (never bare `edge-tts` alone)
    let mut last_cli_err = String::from("edge-tts not found");
    use std::os::windows::process::CommandExt;
    for exe in candidate_python_exes() {
        match Command::new(&exe)
            .creation_flags(0x0000_4000 | 0x0800_0000)
            .args([
                "-m",
                "edge_tts",
                "--voice",
                resolved_voice,
                "--text",
                text,
                "--write-media",
                &path.to_string_lossy(),
                "--rate",
                &format!("{rate_val:+}%"),
                "--pitch",
                &format!("{pitch_val:+}Hz"),
                "--volume",
                &format!("{volume_val:+}%"),
            ])
            .output()
        {
            Ok(output) if output.status.success() => return Ok(()),
            Ok(output) => {
                let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
                last_cli_err = if detail.is_empty() {
                    format!("{} -m edge_tts failed", exe.display())
                } else {
                    detail
                };
            }
            Err(error) => {
                last_cli_err = format!("{} not found: {error}", exe.display());
            }
        }
    }
    for exe in candidate_edge_tts_exes() {
        match Command::new(&exe)
            .creation_flags(0x0000_4000 | 0x0800_0000)
            .args([
                "--voice",
                resolved_voice,
                "--text",
                text,
                "--write-media",
                &path.to_string_lossy(),
                "--rate",
                &format!("{rate_val:+}%"),
                "--pitch",
                &format!("{pitch_val:+}Hz"),
                "--volume",
                &format!("{volume_val:+}%"),
            ])
            .output()
        {
            Ok(output) if output.status.success() => return Ok(()),
            Ok(output) => {
                let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
                last_cli_err = if detail.is_empty() {
                    "edge-tts failed".into()
                } else {
                    detail
                };
            }
            Err(error) => {
                last_cli_err = format!("edge-tts not found: {error}");
            }
        }
    }
    let classified = classify_edge_error(&last_cli_err);
    eprintln!("[TTS Edge CLI error] {last_cli_err} -> {classified}");
    Err(classified)
}

#[cfg(windows)]
fn synthesize_piper_wav(
    text: &str,
    executable: &str,
    model: &str,
    path: &Path,
) -> Result<(), String> {
    if executable.trim().is_empty() || model.trim().is_empty() {
        return Err("Select both the Piper executable and an ONNX voice model.".into());
    }
    use std::os::windows::process::CommandExt;
    let mut child = Command::new(executable)
        .creation_flags(0x0000_4000 | 0x0800_0000)
        .args(["--model", model, "--output_file"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start Piper TTS: {error}"))?;
    child
        .stdin
        .as_mut()
        .ok_or("Piper TTS did not expose a text input")?
        .write_all(text.as_bytes())
        .map_err(|error| format!("Could not send text to Piper TTS: {error}"))?;
    let output = child
        .wait_with_output()
        .map_err(|error| format!("Could not wait for Piper TTS: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Piper TTS failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn parse_pcm16_wav(bytes: &[u8]) -> Result<(u32, u16, Vec<f32>), String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Invalid WAV output from speech synthesizer".into());
    }
    let mut offset = 12usize;
    let mut sample_rate = 22050u32;
    let mut channels = 1u16;
    let mut bits_per_sample = 16u16;
    let mut data_slice: Option<&[u8]> = None;

    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        let payload_start = offset + 8;
        let payload_end = payload_start.saturating_add(chunk_size).min(bytes.len());
        if chunk_id == b"fmt " && payload_end - payload_start >= 16 {
            channels = u16::from_le_bytes([bytes[payload_start + 2], bytes[payload_start + 3]]);
            sample_rate = u32::from_le_bytes([
                bytes[payload_start + 4],
                bytes[payload_start + 5],
                bytes[payload_start + 6],
                bytes[payload_start + 7],
            ]);
            bits_per_sample =
                u16::from_le_bytes([bytes[payload_start + 14], bytes[payload_start + 15]]);
        } else if chunk_id == b"data" {
            data_slice = Some(&bytes[payload_start..payload_end]);
            break;
        }
        offset = payload_start + chunk_size + (chunk_size % 2);
    }

    let raw = data_slice.ok_or("WAV output missing audio data chunk")?;
    if bits_per_sample != 16 {
        return Err(format!("Unsupported WAV bit depth: {bits_per_sample}"));
    }
    let mut mono = Vec::with_capacity(raw.len() / (2 * channels.max(1) as usize));
    let frame_bytes = 2 * channels.max(1) as usize;
    for frame in raw.chunks_exact(frame_bytes) {
        let mut sum = 0.0f32;
        for ch in 0..channels.max(1) as usize {
            let s = i16::from_le_bytes([frame[ch * 2], frame[ch * 2 + 1]]) as f32 / 32768.0;
            sum += s;
        }
        mono.push(sum / channels.max(1) as f32);
    }
    Ok((sample_rate.max(8000), channels.max(1), mono))
}

#[cfg(windows)]
fn decode_wav_trimmed_resampled(
    wav_bytes: &[u8],
    out_rate: u32,
    gain: f32,
    warm_eq: bool,
    deep_sultry: bool,
) -> Result<Vec<f32>, String> {
    let (src_rate, _src_channels, mono_samples) = parse_pcm16_wav(wav_bytes)?;
    let trimmed = trim_silence_pcm(&mono_samples, src_rate);
    let ratio = src_rate as f64 / out_rate as f64;
    let out_len = ((trimmed.len() as f64) / ratio).ceil() as usize;
    let mut resampled = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos as usize;
        if idx >= trimmed.len() {
            break;
        }
        let frac = (pos - idx as f64) as f32;
        let s0 = trimmed[idx];
        let s1 = trimmed.get(idx + 1).copied().unwrap_or(s0);
        resampled.push((s0 + (s1 - s0) * frac) * gain);
    }
    if warm_eq || deep_sultry {
        apply_warm_eq(&mut resampled, out_rate as f32, deep_sultry);
    }
    Ok(resampled)
}

#[cfg(windows)]
struct ReusableAudioPlayer {
    _stream: cpal::Stream,
    queue: std::sync::Arc<Mutex<std::collections::VecDeque<f32>>>,
    out_rate: u32,
    recent_rms: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

#[cfg(windows)]
impl ReusableAudioPlayer {
    fn open(device_name: &str) -> Result<Self, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use std::sync::{
            atomic::{AtomicU32, Ordering},
            Arc,
        };
        let host = cpal::default_host();
        let device = host
            .output_devices()
            .map_err(|e| format!("Could not list audio outputs: {e}"))?
            .find(|d| d.name().ok().as_deref() == Some(device_name))
            .or_else(|| host.default_output_device())
            .ok_or_else(|| format!("Audio output device '{device_name}' not found"))?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("Could not query audio output config: {e}"))?;
        let out_rate = supported.sample_rate().0;
        let out_channels = supported.channels() as usize;
        let queue: Arc<Mutex<std::collections::VecDeque<f32>>> =
            Arc::new(Mutex::new(std::collections::VecDeque::new()));
        let recent_rms = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let err_fn = |err| eprintln!("TTS audio stream error: {err}");

        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => {
                let q = Arc::clone(&queue);
                let rms_out = Arc::clone(&recent_rms);
                device
                    .build_output_stream(
                        &supported.into(),
                        move |data: &mut [f32], _| {
                            let mut sum_sq = 0.0f32;
                            let mut count = 0usize;
                            if let Ok(mut guard) = q.lock() {
                                for frame in data.chunks_mut(out_channels) {
                                    let s = guard.pop_front().unwrap_or(0.0);
                                    sum_sq += s * s;
                                    count += 1;
                                    for sample in frame.iter_mut() {
                                        *sample = s;
                                    }
                                }
                            }
                            let rms = if count > 0 { (sum_sq / count as f32).sqrt() } else { 0.0 };
                            rms_out.store(rms.to_bits(), Ordering::Relaxed);
                        },
                        err_fn,
                        None,
                    )
                    .map_err(|e| format!("Could not build f32 output stream: {e}"))?
            }
            cpal::SampleFormat::I16 => {
                let q = Arc::clone(&queue);
                let rms_out = Arc::clone(&recent_rms);
                device
                    .build_output_stream(
                        &supported.into(),
                        move |data: &mut [i16], _| {
                            let mut sum_sq = 0.0f32;
                            let mut count = 0usize;
                            if let Ok(mut guard) = q.lock() {
                                for frame in data.chunks_mut(out_channels) {
                                    let s = guard.pop_front().unwrap_or(0.0);
                                    sum_sq += s * s;
                                    count += 1;
                                    let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                                    for sample in frame.iter_mut() {
                                        *sample = v;
                                    }
                                }
                            }
                            let rms = if count > 0 { (sum_sq / count as f32).sqrt() } else { 0.0 };
                            rms_out.store(rms.to_bits(), Ordering::Relaxed);
                        },
                        err_fn,
                        None,
                    )
                    .map_err(|e| format!("Could not build i16 output stream: {e}"))?
            }
            cpal::SampleFormat::U16 => {
                let q = Arc::clone(&queue);
                let rms_out = Arc::clone(&recent_rms);
                device
                    .build_output_stream(
                        &supported.into(),
                        move |data: &mut [u16], _| {
                            let mut sum_sq = 0.0f32;
                            let mut count = 0usize;
                            if let Ok(mut guard) = q.lock() {
                                for frame in data.chunks_mut(out_channels) {
                                    let s = guard.pop_front().unwrap_or(0.0);
                                    sum_sq += s * s;
                                    count += 1;
                                    let v = ((s.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
                                    for sample in frame.iter_mut() {
                                        *sample = v;
                                    }
                                }
                            }
                            let rms = if count > 0 { (sum_sq / count as f32).sqrt() } else { 0.0 };
                            rms_out.store(rms.to_bits(), Ordering::Relaxed);
                        },
                        err_fn,
                        None,
                    )
                    .map_err(|e| format!("Could not build u16 output stream: {e}"))?
            }
            other => return Err(format!("Unsupported output sample format: {other:?}")),
        };
        stream
            .play()
            .map_err(|e| format!("Could not start TTS playback: {e}"))?;
        Ok(Self {
            _stream: stream,
            queue,
            out_rate,
            recent_rms,
        })
    }

    fn push_and_wait(&self, app: &AppHandle, wav_bytes: &[u8], gain: f32, warm_eq: bool, deep_sultry: bool, generation: u64, add_gap: bool) -> Result<(), String> {
        let samples = decode_wav_trimmed_resampled(wav_bytes, self.out_rate, gain, warm_eq, deep_sultry)?;
        if let Ok(mut q) = self.queue.lock() {
            q.extend(samples);
            if add_gap {
                // Consistent 190 ms gap between separate chunks
                let gap = (self.out_rate as usize * 190) / 1000;
                q.extend(std::iter::repeat_n(0.0f32, gap));
            }
        }
        while PLAYBACK_GENERATION.load(Ordering::SeqCst) == generation {
            let remaining = self.queue.lock().map(|q| q.len()).unwrap_or(0);
            if remaining == 0 {
                break;
            }
            let rms = f32::from_bits(self.recent_rms.load(Ordering::Relaxed));
            let amp = if rms < 0.015 {
                0.0
            } else {
                ((rms - 0.015) * 4.8).clamp(0.0, 1.0)
            };
            let _ = app.emit("tts-amplitude", amp);
            thread::sleep(Duration::from_millis(22));
        }
        Ok(())
    }
}

#[cfg(windows)]
#[allow(dead_code)]
fn play_wav_on_device(
    app: &AppHandle,
    wav_bytes: &[u8],
    device_name: &str,
    generation: u64,
    volume_percent: u8,
) -> Result<(), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    };

    let (src_rate, _src_channels, mono_samples) = parse_pcm16_wav(wav_bytes)?;
    let gain = (f32::from(volume_percent.min(100))) / 100.0;
    let host = cpal::default_host();
    let device = host
        .output_devices()
        .map_err(|e| format!("Could not list audio outputs: {e}"))?
        .find(|d| d.name().ok().as_deref() == Some(device_name))
        .or_else(|| host.default_output_device())
        .ok_or_else(|| format!("Audio output device '{device_name}' not found"))?;

    let supported = device
        .default_output_config()
        .map_err(|e| format!("Could not query audio output config: {e}"))?;
    let out_rate = supported.sample_rate().0;
    let out_channels = supported.channels() as usize;

    let ratio = src_rate as f64 / out_rate as f64;
    let out_len = ((mono_samples.len() as f64) / ratio).ceil() as usize;
    let mut resampled = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos as usize;
        if idx >= mono_samples.len() {
            break;
        }
        let frac = (pos - idx as f64) as f32;
        let s0 = mono_samples[idx];
        let s1 = mono_samples.get(idx + 1).copied().unwrap_or(s0);
        resampled.push((s0 + (s1 - s0) * frac) * gain);
    }

    let samples = Arc::new(resampled);
    let cursor = Arc::new(AtomicUsize::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let total = samples.len();

    let err_fn = |err| eprintln!("TTS audio stream error: {err}");
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => {
            let samples = Arc::clone(&samples);
            let cursor = Arc::clone(&cursor);
            let done = Arc::clone(&done);
            device
                .build_output_stream(
                    &supported.into(),
                    move |data: &mut [f32], _| {
                        for frame in data.chunks_mut(out_channels) {
                            let idx = cursor.fetch_add(1, Ordering::Relaxed);
                            let s = samples.get(idx).copied().unwrap_or(0.0);
                            if idx >= total {
                                done.store(true, Ordering::Relaxed);
                            }
                            for sample in frame.iter_mut() {
                                *sample = s;
                            }
                        }
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| format!("Could not build f32 output stream: {e}"))?
        }
        cpal::SampleFormat::I16 => {
            let samples = Arc::clone(&samples);
            let cursor = Arc::clone(&cursor);
            let done = Arc::clone(&done);
            device
                .build_output_stream(
                    &supported.into(),
                    move |data: &mut [i16], _| {
                        for frame in data.chunks_mut(out_channels) {
                            let idx = cursor.fetch_add(1, Ordering::Relaxed);
                            let s = samples.get(idx).copied().unwrap_or(0.0);
                            if idx >= total {
                                done.store(true, Ordering::Relaxed);
                            }
                            let q = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                            for sample in frame.iter_mut() {
                                *sample = q;
                            }
                        }
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| format!("Could not build i16 output stream: {e}"))?
        }
        cpal::SampleFormat::U16 => {
            let samples = Arc::clone(&samples);
            let cursor = Arc::clone(&cursor);
            let done = Arc::clone(&done);
            device
                .build_output_stream(
                    &supported.into(),
                    move |data: &mut [u16], _| {
                        for frame in data.chunks_mut(out_channels) {
                            let idx = cursor.fetch_add(1, Ordering::Relaxed);
                            let s = samples.get(idx).copied().unwrap_or(0.0);
                            if idx >= total {
                                done.store(true, Ordering::Relaxed);
                            }
                            let q = ((s.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
                            for sample in frame.iter_mut() {
                                *sample = q;
                            }
                        }
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| format!("Could not build u16 output stream: {e}"))?
        }
        other => return Err(format!("Unsupported output sample format: {other:?}")),
    };

    stream
        .play()
        .map_err(|e| format!("Could not start TTS playback: {e}"))?;

    // Compute real-time RMS amplitude in ~22 ms windows with a clean pause gate
    let window_samples = (out_rate as usize / 45).max(1);
    while !done.load(Ordering::Relaxed) && PLAYBACK_GENERATION.load(Ordering::SeqCst) == generation
    {
        let pos = cursor.load(Ordering::Relaxed);
        let window_end = (pos + window_samples).min(total);
        let amp = if pos < window_end {
            let slice = &samples[pos..window_end];
            let sum_sq: f32 = slice.iter().map(|v| v * v).sum();
            let rms = (sum_sq / slice.len() as f32).sqrt();
            if rms < 0.015 {
                0.0
            } else {
                ((rms - 0.015) * 4.8).clamp(0.0, 1.0)
            }
        } else {
            0.0
        };
        let _ = app.emit("tts-amplitude", amp);
        thread::sleep(Duration::from_millis(22));
    }
    drop(stream);
    let _ = app.emit("tts-amplitude", 0.0_f32);
    Ok(())
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn synthesize_cached_wav(
    app: &AppHandle,
    text: &str,
    voice: &str,
    engine: &str,
    emotion: &str,
    vibe: &str,
    rate: i8,
    pitch: i8,
    piper_executable: &str,
    piper_model: &str,
) -> Result<Vec<u8>, String> {
    let raw_key = format!("{engine}|{voice}|{vibe}|{emotion}|{rate}|{pitch}|{}", text.trim());
    let mem_cache = MEM_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = mem_cache.lock() {
        if let Some(bytes) = map.get(&raw_key) {
            eprintln!("[TTS timing] cache_hit=memory bytes={}", bytes.len());
            let _ = app.emit(
                "tts-engine-used",
                TtsEngineUsedEvent {
                    engine: engine.to_string(),
                    voice: voice.to_string(),
                    fallback_reason: None,
                },
            );
            return Ok(bytes.clone());
        }
    }

    let mut cache_path = cache_key_path(engine, voice, emotion, rate, pitch, text);
    if !vibe.is_empty() && vibe != "default" {
        cache_path = cache_key_path(engine, voice, &format!("{vibe}:{emotion}"), rate, pitch, text);
    }
    if let Ok(bytes) = fs::read(&cache_path) {
        if bytes.len() > 44 {
            eprintln!("[TTS timing] cache_hit=disk bytes={}", bytes.len());
            let _ = app.emit(
                "tts-engine-used",
                TtsEngineUsedEvent {
                    engine: engine.to_string(),
                    voice: voice.to_string(),
                    fallback_reason: None,
                },
            );
            if let Ok(mut map) = mem_cache.lock() {
                if map.len() >= MEM_CACHE_LIMIT {
                    if let Some(k) = map.keys().next().cloned() {
                        map.remove(&k);
                    }
                }
                map.insert(raw_key, bytes.clone());
            }
            return Ok(bytes);
        }
    }
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let kokoro_dir = std::env::current_dir()
        .ok()
        .map(|cwd| {
            let root = if cwd.file_name().and_then(|n| n.to_str()) == Some("src-tauri") {
                cwd.parent().unwrap_or(&cwd).to_path_buf()
            } else {
                cwd
            };
            root.join("models").join("kokoro")
        })
        .filter(|d| d.join("kokoro-v1.0.onnx").is_file() && d.join("voices-v1.0.bin").is_file())
        .or_else(|| {
            std::env::var_os("APPDATA")
                .map(|a| PathBuf::from(a).join("com.aethermate.desktop").join("models").join("kokoro"))
        });

    let tmp_path = cache_path.with_extension("tmp.wav");
    let (used_engine, used_voice, fallback_reason): (&str, String, Option<String>) = match engine {
        "kokoro" => match synthesize_kokoro_wav(text, voice, &tmp_path, emotion, vibe, rate, kokoro_dir.as_deref()) {
            Ok(()) => ("kokoro", voice.to_string(), None),
            Err(kokoro_err) => {
                eprintln!("[TTS fallback] Kokoro -> Edge: {kokoro_err}");
                let edge_voice = "en-US-AriaNeural";
                match synthesize_edge_wav(text, edge_voice, &tmp_path, emotion, vibe, rate, pitch) {
                    Ok(()) => {
                        let _ = app.emit("tts-fallback", format!("Kokoro unavailable ({kokoro_err}); using Edge Neural."));
                        ("edge", edge_voice.to_string(), Some(kokoro_err))
                    }
                    Err(edge_err) => {
                        let reason = format!("Kokoro ({kokoro_err}) & Edge ({edge_err}) failed; using SAPI.");
                        eprintln!("[TTS fallback] {reason}");
                        let _ = app.emit("tts-fallback", reason.clone());
                        synthesize_sapi_wav(text, "female", &tmp_path, emotion, rate)?;
                        ("sapi", "female".to_string(), Some(reason))
                    }
                }
            }
        },
        "edge" => match synthesize_edge_wav(text, voice, &tmp_path, emotion, vibe, rate, pitch) {
            Ok(()) => ("edge", voice.to_string(), None),
            Err(edge_error) => {
                eprintln!("[TTS fallback] {edge_error}");
                let _ = app.emit("tts-fallback", edge_error.clone());
                synthesize_sapi_wav(text, voice, &tmp_path, emotion, rate)?;
                ("sapi", "female".to_string(), Some(edge_error))
            }
        },
        "piper" => {
            synthesize_piper_wav(text, piper_executable, piper_model, &tmp_path)?;
            ("piper", piper_model.to_string(), None)
        }
        _ => {
            synthesize_sapi_wav(text, voice, &tmp_path, emotion, rate)?;
            ("sapi", voice.to_string(), None)
        }
    };
    let _ = app.emit(
        "tts-engine-used",
        TtsEngineUsedEvent {
            engine: used_engine.to_string(),
            voice: used_voice,
            fallback_reason,
        },
    );
    let bytes = fs::read(&tmp_path).map_err(|e| format!("Could not read synthesized WAV: {e}"))?;
    // Cache short lines (<= 160 chars) in memory + disk for instant 0 ms replay
    if text.chars().count() <= 160 && bytes.len() > 44 {
        let _ = fs::rename(&tmp_path, &cache_path);
        if let Ok(mut map) = mem_cache.lock() {
            if map.len() >= MEM_CACHE_LIMIT {
                if let Some(k) = map.keys().next().cloned() {
                    map.remove(&k);
                }
            }
            map.insert(raw_key, bytes.clone());
        }
    } else {
        let _ = fs::remove_file(&tmp_path);
    }
    Ok(bytes)
}

#[allow(clippy::too_many_arguments)]
pub fn prewarm_lines(
    app: AppHandle,
    lines: Vec<(String, String)>,
    voice: String,
    engine: String,
    rate: i8,
    pitch: i8,
    piper_executable: String,
    piper_model: String,
) {
    thread::Builder::new()
        .name("aethermate-tts-prewarm".into())
        .spawn(move || {
            #[cfg(windows)]
            for (text, emotion) in lines {
                if text.trim().is_empty() {
                    continue;
                }
                let _ = synthesize_cached_wav(
                    &app,
                    &text,
                    &voice,
                    &engine,
                    &emotion,
                    "default",
                    rate,
                    pitch,
                    &piper_executable,
                    &piper_model,
                );
            }
        })
        .ok();
}

#[allow(clippy::too_many_arguments)]
pub fn speak(
    app: AppHandle,
    text: String,
    voice: String,
    output_device: String,
    engine: String,
    emotion: String,
    rate: i8,
    pitch: i8,
    piper_executable: String,
    piper_model: String,
) -> Result<(), String> {
    speak_with_options(
        app,
        text,
        voice,
        output_device,
        engine,
        emotion,
        "default".into(),
        rate,
        pitch,
        piper_executable,
        piper_model,
        100,
    )
}

#[allow(clippy::too_many_arguments, dead_code)]
pub fn speak_with_volume(
    app: AppHandle,
    text: String,
    voice: String,
    output_device: String,
    engine: String,
    emotion: String,
    rate: i8,
    pitch: i8,
    piper_executable: String,
    piper_model: String,
    volume_percent: u8,
) -> Result<(), String> {
    speak_with_options(
        app,
        text,
        voice,
        output_device,
        engine,
        emotion,
        "default".into(),
        rate,
        pitch,
        piper_executable,
        piper_model,
        volume_percent,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn speak_with_options(
    app: AppHandle,
    text: String,
    voice: String,
    output_device: String,
    engine: String,
    emotion: String,
    vibe: String,
    rate: i8,
    pitch: i8,
    piper_executable: String,
    piper_model: String,
    volume_percent: u8,
) -> Result<(), String> {
    if text.trim().is_empty() || sanitize_tts_text(&text).is_empty() {
        return Ok(());
    }
    let deep_sultry = vibe == "sultry";
    let vibe_owned = if deep_sultry {
        "flirty".to_string()
    } else {
        vibe.clone()
    };
    let effective_rate = if deep_sultry { rate.saturating_sub(3).clamp(-15, 12) } else { rate };
    let effective_pitch = if deep_sultry { pitch.saturating_sub(4).clamp(-12, 12) } else { pitch };

    let generation = PLAYBACK_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let sentences = split_sentences(&text);
    thread::Builder::new()
        .name("aethermate-tts".into())
        .spawn(move || {
            if PLAYBACK_GENERATION.load(Ordering::SeqCst) != generation {
                return;
            }
            let _activity = TtsActivity::start(app.clone());
            #[cfg(windows)]
            {
                let target_device = if output_device.trim().is_empty() {
                    "default"
                } else {
                    output_device.trim()
                };
                let t_play_total = Instant::now();
                let prefetch_window = 2usize;
                let mut queue: std::collections::VecDeque<
                    std::sync::mpsc::Receiver<(Result<Vec<u8>, String>, u64)>,
                > = std::collections::VecDeque::new();
                let mut next_to_spawn = 0usize;

                let spawn_chunk = |chunk_text: String| {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let app_bg = app.clone();
                    let voice_bg = voice.clone();
                    let engine_bg = engine.clone();
                    let emotion_bg = emotion.clone();
                    let vibe_bg = vibe_owned.clone();
                    let piper_exe_bg = piper_executable.clone();
                    let piper_model_bg = piper_model.clone();
                    thread::spawn(move || {
                        let t_synth = Instant::now();
                        let res = synthesize_cached_wav(
                            &app_bg,
                            &chunk_text,
                            &voice_bg,
                            &engine_bg,
                            &emotion_bg,
                            &vibe_bg,
                            effective_rate,
                            effective_pitch,
                            &piper_exe_bg,
                            &piper_model_bg,
                        );
                        let _ = tx.send((res, t_synth.elapsed().as_millis() as u64));
                    });
                    rx
                };

                let gain = (f32::from(volume_percent.min(100))) / 100.0;
                let mut player: Option<ReusableAudioPlayer> = None;

                for idx in 0..sentences.len() {
                    if PLAYBACK_GENERATION.load(Ordering::SeqCst) != generation {
                        break;
                    }
                    // Keep up to (1 + prefetch_window) chunks in flight (Chunks 2 & 3 while Chunk 1 plays)
                    while next_to_spawn < sentences.len() && queue.len() <= prefetch_window {
                        queue.push_back(spawn_chunk(sentences[next_to_spawn].clone()));
                        next_to_spawn += 1;
                    }

                    let t_wait = Instant::now();
                    let Some(rx) = queue.pop_front() else {
                        break;
                    };
                    let (current_wav, synth_ms) = rx
                        .recv()
                        .unwrap_or_else(|_| (Err("TTS prefetch worker stopped".into()), 0));
                    let queue_wait_ms = t_wait.elapsed().as_millis() as u64;

                    match current_wav {
                        Ok(bytes) => {
                            if player.is_none() {
                                match ReusableAudioPlayer::open(target_device) {
                                    Ok(p) => player = Some(p),
                                    Err(err) => {
                                        let _ = app.emit("app-error", err);
                                        break;
                                    }
                                }
                            }
                            eprintln!(
                                "[TTS timing] chunk={} queue_wait_ms={} synth_ms={} play_start_ms={} bytes={} vol={}%",
                                idx + 1,
                                queue_wait_ms,
                                synth_ms,
                                t_play_total.elapsed().as_millis(),
                                bytes.len(),
                                volume_percent
                            );
                            let add_gap = idx + 1 < sentences.len();
                            let warm_eq = vibe == "flirty" || vibe == "sultry" || matches!(emotion.as_str(), "flirty" | "blush");
                            if let Some(ref p) = player {
                                if let Err(error) = p.push_and_wait(&app, &bytes, gain, warm_eq, deep_sultry, generation, add_gap) {
                                    let _ = app.emit("app-error", error);
                                    break;
                                }
                            }
                        }
                        Err(error) => {
                            let _ = app.emit("app-error", error);
                            break;
                        }
                    }
                }
                drop(player);
                let _ = app.emit("tts-amplitude", 0.0_f32);
            }
            #[cfg(not(windows))]
            {
                let _ = app.emit("app-error", "Speech synthesis is supported on Windows only");
            }
        })
        .map_err(|error| format!("Could not start speech thread: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_sentences_cleanly() {
        let short = split_sentences("Hey! Ready for Valorant? Let's win this.");
        assert_eq!(short, vec!["Hey! Ready for Valorant? Let's win this."]);

        let long_text = format!("{} {}", "a".repeat(120) + ".", "b".repeat(120) + ".");
        let long_parts = split_sentences(&long_text);
        assert_eq!(long_parts.len(), 2);
    }

    #[test]
    fn classifies_edge_403_clearly() {
        let msg = classify_edge_error("WSServerHandshakeError: 403, message='Invalid response status'");
        assert!(msg.contains("403 Handshake"));
    }

    #[test]
    fn emotion_prosody_maps_distinct_values() {
        let (happy_r, _, _, happy_s) = emotion_prosody("happy");
        let (excited_r, _, _, excited_s) = emotion_prosody("excited");
        let (sad_r, _, _, sad_s) = emotion_prosody("sad");
        let (sleepy_r, _, _, sleepy_s) = emotion_prosody("sleepy");
        let (pout_r, _, _, pout_s) = emotion_prosody("pout");
        assert!(excited_r > happy_r);
        assert!(happy_r > sad_r);
        assert!(sleepy_r < sad_r);
        assert_eq!(happy_s, "cheerful");
        assert_eq!(excited_s, "excited");
        assert_eq!(sad_s, "sad");
        assert_eq!(sleepy_s, "calm");
        assert_eq!(pout_s, "disgruntled");
        assert!(pout_r < 0);
    }

    #[test]
    fn sentence_prosody_matches_sentence_type() {
        let (bang_r, bang_p, _) = sentence_prosody_delta("WAIT — nice clutch!!");
        let (ellipsis_r, _, _) = sentence_prosody_delta("Yawn… five more minutes...");
        let (_, q_p, _) = sentence_prosody_delta("Ready for another round?");
        assert!(bang_r > 0 && bang_p > 0);
        assert!(ellipsis_r < -5);
        assert!(q_p > 0);
        let (fast_total, _, _, _) = line_prosody("default", "excited", "Clutch time!!");
        let (slow_total, _, _, _) = line_prosody("default", "sleepy", "Yawn… sleepy~");
        assert!(fast_total > slow_total + 20);
    }

    #[test]
    fn sanitizes_emojis_kaomoji_and_punctuation() {
        let out = sanitize_tts_text("Look at you! ✨ ( •̀ᴗ•́ )و");
        assert_eq!(out, "Look at you!");
        let out2 = sanitize_tts_text("locked-in_mode ,, ready -- go~ 😘");
        assert_eq!(out2, "locked in mode, ready go");
        let out3 = sanitize_tts_text("Stop grinning. (⁄ ⁄>⁄ ▽ ⁄<⁄ ⁄)");
        assert_eq!(out3, "Stop grinning.");
        assert_eq!(sanitize_tts_text("✨ 👀 💢"), "");
    }
}
