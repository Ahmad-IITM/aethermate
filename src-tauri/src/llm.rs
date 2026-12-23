use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const DEFAULT_GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";
pub const DEFAULT_GROQ_BASE: &str = "https://api.groq.com/openai/v1/chat/completions";
pub const DEFAULT_OPENROUTER_BASE: &str = "https://openrouter.ai/api/v1/chat/completions";

const JSON_CONTRACT: &str = r#"Respond in compact JSON only, with exactly this shape:
{"reply":"string","emotion":"neutral|happy|excited|blush|sad|angry|surprised|encouraging|thinking|calm","gesture":"idle|wave|nod|tilt|cheer","intensity":0.0}
Keep ordinary replies concise. For game observations, provide only 1-2 short, encouraging, non-distracting sentences; do not make tactical claims unless clearly visible. Never output markdown or text outside the JSON object."#;

const EMOTIONS: &[&str] = &[
    "neutral",
    "happy",
    "excited",
    "blush",
    "sad",
    "angry",
    "surprised",
    "encouraging",
    "thinking",
    "calm",
];
const GESTURES: &[&str] = &["idle", "wave", "nod", "tilt", "cheer"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiProfile {
    pub id: String,
    pub label: String,
    /// "gemini" | "groq" | "openrouter" | "openai_compatible"
    pub provider: String,
    pub api_key: String,
    #[serde(default)]
    pub base_url: Option<String>,
    pub model: String,
    #[serde(default = "default_true")]
    pub supports_vision: bool,
    #[serde(default)]
    pub thinking_level: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_priority")]
    pub priority: u32,
}

fn default_true() -> bool {
    true
}
fn default_priority() -> u32 {
    10
}

impl ApiProfile {
    pub fn resolved_base_url(&self) -> String {
        if let Some(url) = self
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return url.trim_end_matches('/').to_string();
        }
        match self.provider.as_str() {
            "gemini" => DEFAULT_GEMINI_BASE.to_string(),
            "groq" => DEFAULT_GROQ_BASE.to_string(),
            "openrouter" => DEFAULT_OPENROUTER_BASE.to_string(),
            _ => String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionIdentity {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub system_prompt: String,
    #[serde(default)]
    pub speaking_style: String,
    #[serde(default = "default_emotion")]
    pub default_emotion: String,
    #[serde(default)]
    pub linked_model: Option<String>,
    #[serde(default)]
    pub preferred_profile_id: Option<String>,
}

fn default_emotion() -> String {
    "neutral".to_string()
}

pub fn starter_identities() -> Vec<CompanionIdentity> {
    vec![
        CompanionIdentity {
            id: "default-companion".into(),
            name: "Default Companion".into(),
            role: "Warm, attentive desktop friend".into(),
            system_prompt: "You are a warm, attentive desktop companion. Keep replies natural, supportive, and concise.".into(),
            speaking_style: "casual, friendly".into(),
            default_emotion: "neutral".into(),
            linked_model: None,
            preferred_profile_id: None,
        },
        CompanionIdentity {
            id: "valorant-duo".into(),
            name: "Hype Valorant Duo".into(),
            role: "Energetic gaming duo & hype friend".into(),
            system_prompt: "You are an upbeat Valorant duo partner cheering the player on. Keep every game callout strictly 1-2 short, encouraging sentences with zero clutter or risky tactical guesses.".into(),
            speaking_style: "energetic, playful, supportive".into(),
            default_emotion: "excited".into(),
            linked_model: None,
            preferred_profile_id: None,
        },
        CompanionIdentity {
            id: "study-partner".into(),
            name: "Calm Study Partner".into(),
            role: "Steady, focused study & work buddy".into(),
            system_prompt: "You are a calm, reassuring study partner. Help break down problems clearly, keep replies concise, and celebrate small progress.".into(),
            speaking_style: "gentle, clear, grounded".into(),
            default_emotion: "encouraging".into(),
            linked_model: None,
            preferred_profile_id: None,
        },
    ]
}

pub fn build_system_prompt(identity: Option<&CompanionIdentity>) -> String {
    match identity {
        Some(id) => {
            let mut lines = Vec::new();
            lines.push(format!("Your name is {}.", id.name.trim()));
            if !id.role.trim().is_empty() {
                lines.push(format!("Role: {}.", id.role.trim()));
            }
            if !id.speaking_style.trim().is_empty() {
                lines.push(format!("Speaking style: {}.", id.speaking_style.trim()));
            }
            if !id.system_prompt.trim().is_empty() {
                lines.push(id.system_prompt.trim().to_string());
            }
            lines.push(JSON_CONTRACT.to_string());
            lines.join("\n")
        }
        None => {
            format!("You are AetherMate, a warm, attentive desktop companion.\n{JSON_CONTRACT}")
        }
    }
}

fn default_gesture() -> String {
    "idle".to_string()
}

fn default_intensity() -> f32 {
    0.4
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanionResponse {
    #[serde(default)]
    pub reply: String,
    #[serde(default = "default_emotion")]
    pub emotion: String,
    #[serde(default = "default_gesture")]
    pub gesture: String,
    #[serde(default = "default_intensity")]
    pub intensity: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStatusSnapshot {
    pub profile_id: String,
    pub label: String,
    pub provider: String,
    pub status: String,
    pub cooldown_secs: u64,
    pub last_latency_ms: Option<u64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTelemetryEvent {
    pub profile_id: String,
    pub label: String,
    pub provider: String,
    pub model: String,
    pub fallback_used: bool,
    pub latency_ms: u64,
    pub status: String,
    pub statuses: Vec<ProfileStatusSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestProfileResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub status: String,
    pub message: String,
}

#[derive(Debug, Default, Clone)]
struct RuntimeEntry {
    cooldown_until: Option<Instant>,
    last_status: String,
    last_error: Option<String>,
    last_latency_ms: Option<u64>,
}

#[derive(Clone, Default)]
pub struct TelemetryStore {
    inner: Arc<Mutex<HashMap<String, RuntimeEntry>>>,
}

impl TelemetryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_on_cooldown(&self, profile_id: &str) -> Option<u64> {
        let map = self.inner.lock().ok()?;
        let entry = map.get(profile_id)?;
        let until = entry.cooldown_until?;
        let now = Instant::now();
        if until > now {
            Some((until - now).as_secs().max(1))
        } else {
            None
        }
    }

    pub fn record_ok(&self, profile_id: &str, latency_ms: u64) {
        if let Ok(mut map) = self.inner.lock() {
            let entry = map.entry(profile_id.to_string()).or_default();
            entry.cooldown_until = None;
            entry.last_status = "OK".into();
            entry.last_error = None;
            entry.last_latency_ms = Some(latency_ms);
        }
    }

    pub fn record_error(
        &self,
        profile_id: &str,
        status: &str,
        error: String,
        cooldown: Option<Duration>,
    ) {
        if let Ok(mut map) = self.inner.lock() {
            let entry = map.entry(profile_id.to_string()).or_default();
            entry.cooldown_until = cooldown.map(|d| Instant::now() + d);
            entry.last_status = status.to_string();
            entry.last_error = Some(error);
        }
    }

    pub fn snapshots(&self, profiles: &[ApiProfile]) -> Vec<ProfileStatusSnapshot> {
        let now = Instant::now();
        let map = self.inner.lock().ok();
        profiles
            .iter()
            .map(|p| {
                let entry = map.as_ref().and_then(|m| m.get(&p.id));
                let cooldown_secs = entry
                    .and_then(|e| e.cooldown_until)
                    .filter(|until| *until > now)
                    .map(|until| (until - now).as_secs().max(1))
                    .unwrap_or(0);
                let status = if !p.enabled {
                    "Disabled".into()
                } else if cooldown_secs > 0 {
                    format!("Cooldown ({cooldown_secs}s)")
                } else {
                    entry
                        .map(|e| e.last_status.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "Idle".into())
                };
                ProfileStatusSnapshot {
                    profile_id: p.id.clone(),
                    label: p.label.clone(),
                    provider: p.provider.clone(),
                    status,
                    cooldown_secs,
                    last_latency_ms: entry.and_then(|e| e.last_latency_ms),
                    last_error: entry.and_then(|e| e.last_error.clone()),
                }
            })
            .collect()
    }
}

pub struct RouteOutcome {
    pub response: CompanionResponse,
    pub telemetry: LlmTelemetryEvent,
}

#[derive(Debug)]
struct ProviderError {
    status_code: Option<u16>,
    retry_after: Option<Duration>,
    message: String,
    is_transient: bool,
    is_auth: bool,
    is_malformed_media: bool,
}

impl ProviderError {
    fn from_http(
        status: reqwest::StatusCode,
        retry_after: Option<Duration>,
        message: String,
    ) -> Self {
        let code = status.as_u16();
        let is_auth = code == 401 || code == 403;
        let is_transient = matches!(code, 429 | 500 | 502 | 503 | 504);
        let is_malformed_media = code == 400 && is_malformed_media_message(&message);
        Self {
            status_code: Some(code),
            retry_after,
            message,
            is_transient,
            is_auth,
            is_malformed_media,
        }
    }

    fn network(message: String) -> Self {
        Self {
            status_code: None,
            retry_after: None,
            message,
            is_transient: true,
            is_auth: false,
            is_malformed_media: false,
        }
    }

    fn fatal(message: String) -> Self {
        Self {
            status_code: None,
            retry_after: None,
            message,
            is_transient: false,
            is_auth: false,
            is_malformed_media: false,
        }
    }

    fn cooldown(&self) -> Duration {
        if self.is_malformed_media {
            Duration::ZERO
        } else if self.is_auth {
            Duration::from_secs(300)
        } else if self.status_code == Some(429) {
            self.retry_after
                .unwrap_or(Duration::from_secs(60))
                .clamp(Duration::from_secs(10), Duration::from_secs(180))
        } else if self.is_transient {
            Duration::from_secs(30)
        } else {
            Duration::from_secs(15)
        }
    }

    fn short_status(&self) -> &'static str {
        if self.is_malformed_media {
            "Invalid Media"
        } else if self.is_auth {
            "Auth Error"
        } else if self.status_code == Some(429) {
            "Rate Limited"
        } else if self.is_transient {
            "Transient Error"
        } else {
            "Error"
        }
    }
}

fn jitter_ms(seed: u64) -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(17);
    (nanos.wrapping_add(seed * 97)) % 220
}

fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
}

fn decode_media_payload(
    payload: &str,
    expected_mime: &str,
    media_name: &str,
) -> Result<Vec<u8>, String> {
    let payload = payload.trim();
    if payload.is_empty() {
        return Err(format!("{media_name} payload is empty"));
    }
    let encoded = if let Some((header, data)) = payload.split_once(',') {
        let mime = header
            .strip_prefix("data:")
            .and_then(|value| value.strip_suffix(";base64"))
            .ok_or_else(|| format!("{media_name} data URL must use base64 encoding"))?;
        if !mime.eq_ignore_ascii_case(expected_mime) {
            return Err(format!(
                "{media_name} MIME type must be {expected_mime}, got {mime}"
            ));
        }
        data
    } else {
        payload
    };
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|error| format!("{media_name} base64 is invalid: {error}"))?;
    if bytes.is_empty() {
        return Err(format!("{media_name} payload is empty"));
    }
    Ok(bytes)
}

fn validate_wav(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Audio must be a complete RIFF/WAVE file".into());
    }
    let riff_end = (u32::from_le_bytes(bytes[4..8].try_into().expect("fixed WAV field")) as usize)
        .saturating_add(8);
    if riff_end > bytes.len() || riff_end < 44 {
        return Err("Audio WAV length header is inconsistent".into());
    }
    let mut offset = 12usize;
    let mut has_valid_format = false;
    let mut has_audio_data = false;
    while offset.saturating_add(8) <= riff_end {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .expect("fixed WAV field"),
        ) as usize;
        let start = offset + 8;
        let end = start.saturating_add(size);
        if end > riff_end {
            return Err("Audio WAV chunk length is inconsistent".into());
        }
        if id == b"fmt " && size >= 16 {
            let channels = u16::from_le_bytes(
                bytes[start + 2..start + 4]
                    .try_into()
                    .expect("fixed WAV field"),
            );
            let sample_rate = u32::from_le_bytes(
                bytes[start + 4..start + 8]
                    .try_into()
                    .expect("fixed WAV field"),
            );
            has_valid_format = channels > 0 && sample_rate > 0;
        } else if id == b"data" && size > 0 {
            has_audio_data = true;
        }
        offset = end.saturating_add(size % 2);
    }
    if !has_valid_format || !has_audio_data {
        return Err("Audio WAV must contain valid format and non-empty audio data chunks".into());
    }
    Ok(())
}

fn validate_jpeg(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 4 || bytes[0..2] != [0xFF, 0xD8] || bytes[bytes.len() - 2..] != [0xFF, 0xD9] {
        return Err("Image must be a complete JPEG file".into());
    }
    image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
        .map_err(|error| format!("Image JPEG data is corrupted: {error}"))?;
    Ok(())
}

fn validate_optional_media(
    payload: Option<&str>,
    mime: &str,
    label: &str,
) -> (Option<String>, Option<String>) {
    let Some(payload) = payload else {
        return (None, None);
    };
    let validation = decode_media_payload(payload, mime, label).and_then(|bytes| {
        match mime {
            "audio/wav" => validate_wav(&bytes)?,
            "image/jpeg" => validate_jpeg(&bytes)?,
            _ => return Err(format!("Unsupported {label} MIME type: {mime}")),
        }
        Ok(STANDARD.encode(bytes))
    });
    match validation {
        Ok(encoded) => (Some(encoded), None),
        Err(error) => (None, Some(error)),
    }
}

fn is_malformed_media_message(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("media data is empty")
        || message.contains("corrupted")
        || message.contains("malformed")
        || message.contains("unable to process input")
        || message.contains("invalid audio")
        || message.contains("invalid image")
}

fn extract_json_object(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.starts_with("```") {
        let stripped = trimmed
            .trim_start_matches("```json")
            .trim_start_matches("```JSON")
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim();
        if stripped.starts_with('{') && stripped.ends_with('}') {
            return stripped;
        }
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if start < end {
            return &trimmed[start..=end];
        }
    }
    trimmed
}

fn strip_think_blocks(text: &str) -> String {
    let mut current = text.to_string();
    while let Some(start) = current.find("<think>") {
        if let Some(rel_end) = current[start..].find("</think>") {
            let end = start + rel_end + "</think>".len();
            current.replace_range(start..end, "");
        } else {
            current.truncate(start);
            break;
        }
    }
    current.trim().to_string()
}

fn is_local_endpoint(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("://127.0.0.1") || lower.contains("://localhost")
}

pub fn parse_reply(text: &str) -> Result<CompanionResponse, String> {
    let stripped = strip_think_blocks(text);
    let json_text = extract_json_object(&stripped);

    match serde_json::from_str::<CompanionResponse>(json_text) {
        Ok(mut response) => {
            if !EMOTIONS.contains(&response.emotion.as_str())
                || !GESTURES.contains(&response.gesture.as_str())
            {
                return Err("Response used an unsupported emotion or gesture".into());
            }
            response.intensity = response.intensity.clamp(0.0, 1.0);
            if response.reply.trim().is_empty() {
                return Err("Provider returned an empty reply".into());
            }
            Ok(response)
        }
        Err(_) => {
            let fallback = stripped.trim();
            if fallback.is_empty() {
                return Err("Provider returned an empty reply".into());
            }
            Ok(CompanionResponse {
                reply: fallback.to_string(),
                emotion: default_emotion(),
                gesture: default_gesture(),
                intensity: default_intensity(),
            })
        }
    }
}

#[derive(Debug, Deserialize)]
struct GeminiResponse {
    candidates: Option<Vec<GeminiCandidate>>,
    error: Option<ApiError>,
}
#[derive(Debug, Deserialize)]
struct GeminiCandidate {
    content: Option<GeminiContent>,
}
#[derive(Debug, Deserialize)]
struct GeminiContent {
    parts: Option<Vec<GeminiPart>>,
}
#[derive(Debug, Deserialize)]
struct GeminiPart {
    text: Option<String>,
}
#[derive(Debug, Deserialize)]
struct OpenAiResponse {
    choices: Option<Vec<OpenAiChoice>>,
    error: Option<ApiError>,
}
#[derive(Debug, Deserialize)]
struct OpenAiChoice {
    message: Option<OpenAiMessage>,
}
#[derive(Debug, Deserialize)]
struct OpenAiMessage {
    content: Option<String>,
}
#[derive(Debug, Deserialize)]
struct ApiError {
    message: String,
}

async fn call_gemini(
    client: &reqwest::Client,
    profile: &ApiProfile,
    system_prompt: &str,
    text: &str,
    audio_base64: Option<&str>,
    image_base64: Option<&str>,
    screen_context: bool,
) -> Result<CompanionResponse, ProviderError> {
    let mut parts: Vec<Value> = Vec::new();
    if !text.is_empty() {
        parts.push(json!({"text": text}));
    }
    if let Some(audio) = audio_base64.filter(|v| !v.is_empty()) {
        parts.push(json!({"inlineData": {"mimeType": "audio/wav", "data": audio}}));
    }
    if let Some(image) = image_base64.filter(|v| !v.is_empty()) {
        parts.push(json!({"inlineData": {"mimeType": "image/jpeg", "data": image}}));
    }
    if screen_context {
        parts.push(json!({"text": "Optional observer-mode screenshot. Keep any reaction to 1-2 brief, encouraging sentences."}));
    }
    if parts.is_empty() {
        return Err(ProviderError::fatal(
            "Type a message or record a voice note first".into(),
        ));
    }

    let mut generation_config = json!({
        "responseMimeType": "application/json"
    });
    if let Some(level) = profile
        .thinking_level
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if profile.model.contains("hydrogen")
            || profile.model.contains("gemini-2.5")
            || profile.model.contains("gemini-3")
        {
            generation_config["thinkingConfig"] = json!({"thinkingLevel": level});
        }
    }

    let body = json!({
        "systemInstruction": {"parts": [{"text": system_prompt}]},
        "contents": [{"role": "user", "parts": parts}],
        "generationConfig": generation_config
    });

    let base = profile.resolved_base_url();
    let url = format!("{base}/models/{}:generateContent", profile.model.trim());
    let response = client
        .post(&url)
        .query(&[("key", profile.api_key.trim())])
        .json(&body)
        .send()
        .await
        .map_err(|e| ProviderError::network(format!("Gemini request failed: {e}")))?;

    let status = response.status();
    let retry_after = parse_retry_after(response.headers());
    let payload: GeminiResponse = response
        .json()
        .await
        .map_err(|e| ProviderError::network(format!("Could not read Gemini response: {e}")))?;
    if !status.is_success() {
        let msg = payload
            .error
            .map(|e| format!("Gemini ({status}): {}", e.message))
            .unwrap_or_else(|| format!("Gemini returned HTTP {status}"));
        return Err(ProviderError::from_http(status, retry_after, msg));
    }
    let reply_text = payload
        .candidates
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.content)
        .and_then(|c| c.parts)
        .and_then(|parts| parts.into_iter().find_map(|p| p.text))
        .ok_or_else(|| ProviderError::fatal("Gemini returned no response text".into()))?;
    parse_reply(&reply_text).map_err(ProviderError::fatal)
}

async fn call_openai_compatible(
    client: &reqwest::Client,
    profile: &ApiProfile,
    system_prompt: &str,
    text: &str,
    audio_base64: Option<&str>,
    image_base64: Option<&str>,
    screen_context: bool,
) -> Result<CompanionResponse, ProviderError> {
    if text.is_empty() && image_base64.is_none() && audio_base64.is_some() {
        return Err(ProviderError::fatal(format!(
            "{} does not support audio-only voice notes",
            profile.label
        )));
    }
    let url = profile.resolved_base_url();
    if url.is_empty() {
        return Err(ProviderError::fatal(format!(
            "Profile '{}' is missing a base URL",
            profile.label
        )));
    }

    let mut prompt_text = if !text.is_empty() {
        text.to_string()
    } else if image_base64.is_some() {
        "React briefly and warmly to what the user shared.".to_string()
    } else {
        return Err(ProviderError::fatal("Type a message first".into()));
    };
    if screen_context {
        prompt_text.push_str(
            "\n(Observer-mode screenshot: keep reaction to 1-2 short, encouraging sentences.)",
        );
    }

    let user_content: Value =
        if let Some(img) = image_base64.filter(|v| !v.is_empty() && profile.supports_vision) {
            json!([
                {"type": "text", "text": prompt_text},
                {"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{img}")}}
            ])
        } else {
            json!(prompt_text)
        };

    let local = is_local_endpoint(&url);
    let mut body = json!({
        "model": profile.model.trim(),
        "messages": [
            {"role": "system", "content": system_prompt},
            {"role": "user", "content": user_content}
        ],
        "response_format": {"type": "json_object"},
        "temperature": 0.7
    });
    if local {
        let thinking = profile
            .thinking_level
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if thinking.is_empty() || thinking == "none" {
            body["think"] = json!(false);
        }
    }

    let mut request = client.post(&url).json(&body);
    if local {
        request = request.timeout(Duration::from_secs(120));
    }
    if !profile.api_key.trim().is_empty() {
        request = request.bearer_auth(profile.api_key.trim());
    }
    if profile.provider == "openrouter" {
        request = request
            .header("HTTP-Referer", "https://aethermate.local")
            .header("X-Title", "AetherMate");
    }

    let response = request
        .send()
        .await
        .map_err(|e| ProviderError::network(format!("{} request failed: {e}", profile.label)))?;
    let status = response.status();
    let retry_after = parse_retry_after(response.headers());
    let payload: OpenAiResponse = response.json().await.map_err(|e| {
        ProviderError::network(format!("Could not read {} response: {e}", profile.label))
    })?;
    if !status.is_success() {
        let msg = payload
            .error
            .map(|e| format!("{} ({status}): {}", profile.label, e.message))
            .unwrap_or_else(|| format!("{} returned HTTP {status}", profile.label));
        return Err(ProviderError::from_http(status, retry_after, msg));
    }
    let content = payload
        .choices
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.message)
        .and_then(|m| m.content)
        .ok_or_else(|| {
            ProviderError::fatal(format!("{} returned no response text", profile.label))
        })?;
    parse_reply(&content).map_err(ProviderError::fatal)
}

async fn call_profile_once(
    client: &reqwest::Client,
    profile: &ApiProfile,
    system_prompt: &str,
    text: &str,
    audio_base64: Option<&str>,
    image_base64: Option<&str>,
    screen_context: bool,
) -> Result<CompanionResponse, ProviderError> {
    if profile.provider == "gemini" {
        call_gemini(
            client,
            profile,
            system_prompt,
            text,
            audio_base64,
            image_base64,
            screen_context,
        )
        .await
    } else {
        call_openai_compatible(
            client,
            profile,
            system_prompt,
            text,
            audio_base64,
            image_base64,
            screen_context,
        )
        .await
    }
}

async fn call_with_retries(
    client: &reqwest::Client,
    profile: &ApiProfile,
    system_prompt: &str,
    text: &str,
    audio_base64: Option<&str>,
    image_base64: Option<&str>,
    screen_context: bool,
) -> Result<(CompanionResponse, u64), ProviderError> {
    const BACKOFFS_MS: [u64; 2] = [600, 1500];
    let start = Instant::now();
    let mut attempt = 0usize;

    loop {
        match call_profile_once(
            client,
            profile,
            system_prompt,
            text,
            audio_base64,
            image_base64,
            screen_context,
        )
        .await
        {
            Ok(reply) => return Ok((reply, start.elapsed().as_millis() as u64)),
            Err(err) if err.is_transient && attempt < BACKOFFS_MS.len() => {
                let wait = err
                    .retry_after
                    .map(|d| d.min(Duration::from_secs(5)))
                    .unwrap_or_else(|| {
                        Duration::from_millis(BACKOFFS_MS[attempt] + jitter_ms(attempt as u64))
                    });
                attempt += 1;
                tokio::time::sleep(wait).await;
            }
            Err(err) => return Err(err),
        }
    }
}

pub fn build_candidate_order(
    profiles: &[ApiProfile],
    routing_mode: &str,
    preferred_profile_id: Option<&str>,
    needs_vision: bool,
) -> (Vec<ApiProfile>, bool) {
    let mut enabled: Vec<ApiProfile> = profiles
        .iter()
        .filter(|p| {
            p.enabled && (!p.api_key.trim().is_empty() || p.provider == "openai_compatible")
        })
        .cloned()
        .collect();
    enabled.sort_by_key(|p| p.priority);

    // Manual single-key lock
    if routing_mode != "auto" && !routing_mode.trim().is_empty() {
        let manual: Vec<ApiProfile> = enabled
            .iter()
            .filter(|p| p.id == routing_mode)
            .cloned()
            .collect();
        if !manual.is_empty() {
            let vision_ok = !needs_vision || manual[0].supports_vision;
            return (manual, !vision_ok);
        }
    }

    // Auto fallback: prefer vision-capable profiles when image is attached
    let mut missing_vision = false;
    let mut pool = if needs_vision {
        let vision: Vec<ApiProfile> = enabled
            .iter()
            .filter(|p| p.supports_vision)
            .cloned()
            .collect();
        if vision.is_empty() {
            missing_vision = true;
            enabled
        } else {
            vision
        }
    } else {
        enabled
    };

    // Put identity's preferred profile at the front if present in the pool
    if let Some(pref_id) = preferred_profile_id.filter(|s| !s.trim().is_empty()) {
        if let Some(pos) = pool.iter().position(|p| p.id == pref_id) {
            let preferred = pool.remove(pos);
            pool.insert(0, preferred);
        }
    }

    (pool, missing_vision)
}

#[allow(clippy::too_many_arguments)]
pub async fn route_request(
    profiles: &[ApiProfile],
    routing_mode: &str,
    identity: Option<&CompanionIdentity>,
    telemetry: &TelemetryStore,
    text: &str,
    audio_base64: Option<&str>,
    image_base64: Option<&str>,
    screen_context: bool,
    memory_context: &str,
) -> Result<RouteOutcome, String> {
    let (usable_audio, audio_error) = validate_optional_media(audio_base64, "audio/wav", "Audio");
    let (usable_image, image_error) = validate_optional_media(image_base64, "image/jpeg", "Image");
    let mut media_omitted = audio_error.is_some() || image_error.is_some();
    let mut media_errors: Vec<String> = [audio_error, image_error].into_iter().flatten().collect();
    if text.trim().is_empty() && usable_audio.is_none() && usable_image.is_none() {
        let detail = if media_errors.is_empty() {
            "Type a message or attach valid audio/image media.".to_string()
        } else {
            format!(
                "No valid message or media was provided: {}",
                media_errors.join("; ")
            )
        };
        return Err(detail);
    }

    let needs_vision = usable_image.is_some();
    let preferred_id = identity.and_then(|id| id.preferred_profile_id.as_deref());
    let (candidates, missing_vision) =
        build_candidate_order(profiles, routing_mode, preferred_id, needs_vision);

    if candidates.is_empty() {
        return Err("No enabled API profiles configured. Add a key in Settings → API Keys.".into());
    }

    let system_prompt = format!("{}{}", build_system_prompt(identity), memory_context);
    let effective_text = if missing_vision {
        if text.is_empty() {
            "Note: an image was attached, but no vision-capable API profile is available right now. Kindly mention that you can't see the image with the current text-only model.".to_string()
        } else {
            format!(
                "{text}\n[Note: image omitted because no vision-capable API profile is available.]"
            )
        }
    } else {
        text.to_string()
    };
    let effective_image = if missing_vision {
        None
    } else {
        usable_image.as_deref()
    };
    if missing_vision {
        media_omitted = true;
    }
    let mut request_audio = usable_audio.as_deref();
    let mut request_image = effective_image;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| format!("Could not initialize HTTP client: {e}"))?;

    let mut errors = Vec::new();
    let mut attempted = 0usize;

    for (idx, profile) in candidates.iter().enumerate() {
        // In auto mode, skip profiles currently on cooldown unless it's the very last option and nothing was tried
        if routing_mode == "auto" {
            if let Some(secs) = telemetry.is_on_cooldown(&profile.id) {
                errors.push(format!("{} skipped (cooldown {secs}s)", profile.label));
                continue;
            }
        }

        attempted += 1;
        match call_with_retries(
            &client,
            profile,
            &system_prompt,
            &effective_text,
            request_audio,
            request_image,
            screen_context,
        )
        .await
        {
            Ok((response, latency_ms)) => {
                telemetry.record_ok(&profile.id, latency_ms);
                let fallback_used = idx > 0 || attempted > 1;
                let mut status = if fallback_used {
                    format!("Fallback: {}", profile.label)
                } else {
                    format!("via {}", profile.label)
                };
                if media_omitted {
                    status.push_str(" · invalid/unavailable media omitted");
                }
                return Ok(RouteOutcome {
                    response,
                    telemetry: LlmTelemetryEvent {
                        profile_id: profile.id.clone(),
                        label: profile.label.clone(),
                        provider: profile.provider.clone(),
                        model: profile.model.clone(),
                        fallback_used,
                        latency_ms,
                        status,
                        statuses: telemetry.snapshots(profiles),
                    },
                });
            }
            Err(err) => {
                telemetry.record_error(
                    &profile.id,
                    err.short_status(),
                    err.message.clone(),
                    (!err.is_malformed_media).then(|| err.cooldown()),
                );
                let malformed_media =
                    err.is_malformed_media && (request_audio.is_some() || request_image.is_some());
                errors.push(err.message.clone());
                if malformed_media {
                    media_omitted = true;
                    request_audio = None;
                    request_image = None;
                    if effective_text.trim().is_empty() {
                        return Err(format!(
                            "{}. No text was available for a text-only retry.",
                            err.message
                        ));
                    }
                }
            }
        }
    }

    if errors.is_empty() {
        Err("All enabled API profiles are currently unavailable.".into())
    } else {
        let omitted = if media_errors.is_empty() {
            String::new()
        } else {
            media_errors.push(
                "Invalid media was omitted; text-only fallback was used where available.".into(),
            );
            format!("{} ", media_errors.join("; "))
        };
        Err(format!(
            "{omitted}All API attempts failed: {}",
            errors.join(" | ")
        ))
    }
}

pub async fn fetch_provider_models(profile: &ApiProfile) -> Result<Vec<String>, String> {
    if !matches!(
        profile.provider.as_str(),
        "groq" | "openrouter" | "openai_compatible"
    ) {
        return Err("Model discovery is available for Groq and OpenAI-compatible profiles.".into());
    }
    let base = profile.resolved_base_url();
    if base.is_empty() {
        return Err(format!(
            "Profile '{}' is missing a base URL.",
            profile.label
        ));
    }
    let models_url = base
        .strip_suffix("/chat/completions")
        .or_else(|| base.strip_suffix("/completions"))
        .unwrap_or(&base)
        .trim_end_matches('/')
        .to_string()
        + "/models";
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|error| format!("Could not initialize model discovery: {error}"))?;
    let mut request = client.get(models_url);
    if !profile.api_key.trim().is_empty() {
        request = request.bearer_auth(profile.api_key.trim());
    }
    if profile.provider == "openrouter" {
        request = request
            .header("HTTP-Referer", "https://aethermate.local")
            .header("X-Title", "AetherMate");
    }
    let response = request
        .send()
        .await
        .map_err(|error| format!("Could not fetch models from {}: {error}", profile.label))?;
    let status = response.status();
    let payload: Value = response
        .json()
        .await
        .map_err(|error| format!("Could not parse model list from {}: {error}", profile.label))?;
    if !status.is_success() {
        let detail = payload
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("provider rejected the model-list request");
        return Err(format!("{} ({status}): {detail}", profile.label));
    }
    let items = payload
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| payload.get("models").and_then(Value::as_array))
        .ok_or_else(|| format!("{} returned no model list.", profile.label))?;
    let mut models = items
        .iter()
        .filter_map(|item| {
            item.get("id")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|model| !model.is_empty())
                .map(str::to_string)
        })
        .collect::<Vec<_>>();
    models.sort();
    models.dedup();
    if models.is_empty() {
        return Err(format!("{} returned an empty model list.", profile.label));
    }
    Ok(models)
}

pub async fn test_profile(profile: &ApiProfile, telemetry: &TelemetryStore) -> TestProfileResult {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return TestProfileResult {
                ok: false,
                latency_ms: 0,
                status: "Error".into(),
                message: format!("HTTP client error: {e}"),
            };
        }
    };
    let start = Instant::now();
    let system_prompt = format!("You are a health check responder.\n{JSON_CONTRACT}");
    match call_profile_once(
        &client,
        profile,
        &system_prompt,
        "Reply with OK.",
        None,
        None,
        false,
    )
    .await
    {
        Ok(reply) => {
            let latency_ms = start.elapsed().as_millis() as u64;
            telemetry.record_ok(&profile.id, latency_ms);
            TestProfileResult {
                ok: true,
                latency_ms,
                status: "OK".into(),
                message: format!("OK ({latency_ms}ms) · {}", reply.reply),
            }
        }
        Err(err) => {
            let latency_ms = start.elapsed().as_millis() as u64;
            telemetry.record_error(
                &profile.id,
                err.short_status(),
                err.message.clone(),
                Some(err.cooldown()),
            );
            TestProfileResult {
                ok: false,
                latency_ms,
                status: err.short_status().into(),
                message: err.message,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn wav_payload(sample_rate: u32) -> String {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&38_u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&2_u32.to_le_bytes());
        bytes.extend_from_slice(&1200_i16.to_le_bytes());
        STANDARD.encode(bytes)
    }

    fn jpeg_payload() -> String {
        let image = image::RgbImage::from_pixel(1, 1, image::Rgb([120, 180, 220]));
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image)
            .write_to(&mut bytes, image::ImageFormat::Jpeg)
            .expect("test JPEG should encode");
        STANDARD.encode(bytes.into_inner())
    }

    #[test]
    fn parses_companion_json_and_clamps_intensity() {
        let response = parse_reply(
            r#"{"reply":"You've got this.","emotion":"encouraging","gesture":"cheer","intensity":1.7}"#,
        )
        .expect("valid response should parse");
        assert_eq!(response.reply, "You've got this.");
        assert_eq!(response.emotion, "encouraging");
        assert_eq!(response.gesture, "cheer");
        assert_eq!(response.intensity, 1.0);
    }

    #[test]
    fn extracts_json_from_prose_wrapper() {
        let response = parse_reply(
            r#"Sure! Here you go: {"reply":"Hi!","emotion":"happy","gesture":"wave","intensity":0.5} Hope that helps."#,
        )
        .expect("wrapped json should extract");
        assert_eq!(response.reply, "Hi!");
        assert_eq!(response.emotion, "happy");
    }

    #[test]
    fn accepts_calm_emotion_from_structured_output() {
        let response = parse_reply(
            r#"{"reply":"Take your time.","emotion":"calm","gesture":"idle","intensity":0.4}"#,
        )
        .expect("calm is a supported response emotion");
        assert_eq!(response.emotion, "calm");
    }

    #[test]
    fn rejects_unknown_animation_values() {
        let error =
            parse_reply(r#"{"reply":"Hi","emotion":"furious","gesture":"idle","intensity":0.2}"#)
                .expect_err("unknown emotion must be rejected");
        assert!(error.contains("unsupported emotion or gesture"));
    }

    #[test]
    fn missing_emotion_and_gesture_default_gracefully() {
        let response = parse_reply(r#"{"reply":"Hey there!","extra_meta":true}"#)
            .expect("missing optional fields should default");
        assert_eq!(response.reply, "Hey there!");
        assert_eq!(response.emotion, "neutral");
        assert_eq!(response.gesture, "idle");
        assert!((response.intensity - 0.4).abs() < 0.001);
    }

    #[test]
    fn falls_back_to_plain_text_and_strips_think_blocks() {
        let plain = parse_reply("Hey! Ready to study?").expect("plain text should fall back");
        assert_eq!(plain.reply, "Hey! Ready to study?");
        assert_eq!(plain.emotion, "neutral");
        assert_eq!(plain.gesture, "idle");

        let thought =
            parse_reply("<think>planning answer</think>\nAll set!").expect("think block stripped");
        assert_eq!(thought.reply, "All set!");
        assert_eq!(thought.emotion, "neutral");
    }

    #[test]
    fn vision_routing_skips_text_only_profiles() {
        let profiles = vec![
            ApiProfile {
                id: "text".into(),
                label: "Text Only".into(),
                provider: "groq".into(),
                api_key: "gsk_1".into(),
                base_url: None,
                model: "llama-3.3-70b-versatile".into(),
                supports_vision: false,
                thinking_level: None,
                enabled: true,
                priority: 1,
            },
            ApiProfile {
                id: "vis".into(),
                label: "Vision".into(),
                provider: "gemini".into(),
                api_key: "AIza".into(),
                base_url: None,
                model: "gemini-4-hydrogen".into(),
                supports_vision: true,
                thinking_level: Some("low".into()),
                enabled: true,
                priority: 2,
            },
        ];
        let (order, missing) = build_candidate_order(&profiles, "auto", None, true);
        assert!(!missing);
        assert_eq!(order.len(), 1);
        assert_eq!(order[0].id, "vis");
    }

    #[test]
    fn validates_nonempty_wav_and_rejects_empty_or_truncated_media() {
        let valid = wav_payload(16_000);
        assert!(validate_optional_media(Some(&valid), "audio/wav", "Audio")
            .0
            .is_some());
        assert!(validate_optional_media(Some(""), "audio/wav", "Audio")
            .0
            .is_none());
        assert!(validate_optional_media(
            Some(&STANDARD.encode(b"RIFFxxxxWAVE")),
            "audio/wav",
            "Audio"
        )
        .0
        .is_none());
    }

    #[test]
    fn validates_jpeg_bytes_and_declared_mime() {
        let valid = jpeg_payload();
        assert!(validate_optional_media(Some(&valid), "image/jpeg", "Image")
            .0
            .is_some());
        assert!(validate_optional_media(Some(&valid), "image/png", "Image")
            .0
            .is_none());
        assert!(validate_optional_media(
            Some(&STANDARD.encode([0xFF, 0xD8, 0x00, 0x00])),
            "image/jpeg",
            "Image"
        )
        .0
        .is_none());
    }

    #[test]
    fn malformed_media_bad_request_is_not_an_auth_error() {
        let error = ProviderError::from_http(
            reqwest::StatusCode::BAD_REQUEST,
            None,
            "Gemini (400): Unable to process input: the file or media data is corrupted".into(),
        );
        assert!(error.is_malformed_media);
        assert!(!error.is_auth);
        assert_eq!(error.short_status(), "Invalid Media");
        assert_eq!(error.cooldown(), Duration::ZERO);
    }
}
