import "./style.css";
import { invoke } from "@tauri-apps/api/core";
import { listen, emit } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Avatar2D, DEFAULT_AVATAR_PACK } from "./renderer2d.js";
import { HoverLineBag, DEFAULT_IDLE_CATEGORIES, HOVER_EXPRESSIONS } from "./hoverLines.js";
import { CompanionSfx } from "./sfx.js";
import { ParticleFx } from "./particles.js";

const hoverBag = new HoverLineBag(DEFAULT_IDLE_CATEGORIES);
const sfx = new CompanionSfx();

const windowMode = new URLSearchParams(window.location.search).get("window") || "main";
document.body.classList.add(`mode-${windowMode}`);

const $ = (selector) => document.querySelector(selector);
const particles = windowMode === "main" ? new ParticleFx($("#particles-layer")) : null;
const avatar2d =
  windowMode === "main"
    ? new Avatar2D($("#avatar-canvas"), {
        onInteract: ({ zone, active }) => {
          if (zone === "head") {
            sfx.playSparkle();
            if (!state.isFullscreenEco) particles?.burst("heart", 3);
            showWhisperCue("*headpat* (⁄ ⁄>⁄ ▽ ⁄<⁄ ⁄)", 2600);
            resetIdleLineTimer();
          } else if (zone === "cheek") {
            sfx.playGiggle();
            if (!state.isFullscreenEco) particles?.burst("angry", 2);
            showWhisperCue("H-hey! >_<", 2200);
          } else if (zone === "chibi") {
            sfx.playSparkle();
            if (!state.isFullscreenEco) particles?.burst("sparkle", 4);
            showWhisperCue(active ? "Chibi mode! ✨" : "Back to normal~", 2400);
          }
        }
      })
    : null;
let avatar3d = null;
const windowApi = getCurrentWindow();

const PROVIDER_DEFAULTS = {
  gemini: {
    baseUrl: "https://generativelanguage.googleapis.com/v1beta",
    model: "gemini-4-hydrogen",
    thinkingLevel: "low",
    vision: true
  },
  groq: {
    baseUrl: "https://api.groq.com/openai/v1/chat/completions",
    model: "openai/gpt-oss-120b",
    thinkingLevel: "",
    vision: false
  },
  openrouter: {
    baseUrl: "https://openrouter.ai/api/v1/chat/completions",
    model: "meta-llama/llama-3.3-70b-instruct:free",
    thinkingLevel: "",
    vision: false
  },
  openai_compatible: {
    baseUrl: "http://localhost:11434/v1/chat/completions",
    model: "llama3.2",
    thinkingLevel: "",
    vision: false
  }
};

const state = {
  settings: null,
  models: [],
  memoryFacts: [],
  activeModel: "default",
  statuses: [],
  editingProfileId: null,
  creatingIdentity: false,
  screenTimer: null,
  recording: false,
  continuousTimer: null,
  proactiveTimer: null,
  proactiveBusy: false,
  ttsPlaying: false,
  lastInteractionAt: Date.now(),
  resizeMode: false,
  moveMode: false,
  toastTimer: null,
  ttsFallbackNotified: false,
  whisperTimer: null,
  lastEmotion: { emotion: "neutral", gesture: "idle", intensity: 0.3 },
  lastBoopAt: 0,
  lastHoverAt: 0,
  lastSpeechEndedAt: 0,
  lastHoverVoiceAt: 0,
  clickComboCount: 0,
  clickComboTimer: null,
  longHoverTimer: null,
  idleLineTimer: null,
  lastTypingAt: 0,
  pomodoroTimer: null,
  lastAppCueAt: {},
  isFullscreenEco: false
};

function makeId(prefix) {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
}

function showWhisperCue(text, duration = 3600) {
  const bubble = $("#whisper-bubble");
  bubble.textContent = text;
  bubble.classList.remove("hidden");
  requestAnimationFrame(() => bubble.classList.add("visible"));
  clearTimeout(state.whisperTimer);
  state.whisperTimer = setTimeout(() => {
    bubble.classList.remove("visible");
    setTimeout(() => bubble.classList.add("hidden"), 200);
  }, duration);
}

function updatePomodoroTimer() {
  clearInterval(state.pomodoroTimer);
  state.pomodoroTimer = null;
  if (windowMode !== "main" || !state.settings?.pomodoroEnabled) return;
  const mins = Math.max(5, Math.min(120, Number(state.settings.pomodoroMinutes) || 45));
  state.pomodoroTimer = setInterval(() => {
    if (!state.settings?.masterEnabled || state.ttsPlaying || state.recording) return;
    particles?.burst("sparkle", 3);
    sfx.playIdleChime();
    showWhisperCue("Time for a quick stretch & sip of water! 💧", 5000);
    if (state.settings.hoverVoiceEnabled && state.settings.ttsEnabled) {
      invoke("speak_hover", {
        text: "Hey, quick stretch and water break! You've earned it.",
        emotion: "encouraging",
        volume: Number(state.settings.idleVoiceVolume ?? 65)
      }).catch(() => {});
    }
  }, mins * 60_000);
}

const LONG_HOVER_LINES = [
  { text: "You've been staring for a while… like what you see?", emotion: "blush" },
  { text: "Five whole seconds of eye contact… bold move.", emotion: "blush" },
  { text: "Still hovering? Come say hi properly!", emotion: "excited" },
  { text: "Don't linger too long, you're making me blush.", emotion: "blush" },
  { text: "Are you admiring me or did you zone out?", emotion: "wink" },
  { text: "Hmph… hovering without saying a word?", emotion: "pout" },
  { text: "Mm… cozy vibes… I might doze off here~", emotion: "sleepy" }
];

const MULTI_CLICK_LINES = {
  2: { text: "Hey! Double click? Trying to open my heart?", emotion: "wink" },
  3: { text: "Three clicks already! Someone wants my attention.", emotion: "blush" },
  4: { text: "H-hey! Four pokes in a row?! You're teasing me!", emotion: "pout" },
  5: { text: "Okay, okay! Five taps — I'm officially flustered!", emotion: "surprised" }
};

function speakReactionLine(text, emotion = "blush", fx = "heart") {
  const picked =
    avatar2d && $("#avatar-2d")?.classList.contains("active")
      ? avatar2d.pickAvailableEmotion(emotion)
      : emotion;
  showWhisperCue(text, 3400);
  if (!state.isFullscreenEco) particles?.burst(fx, 3);
  avatar2d?.triggerHoverExpression(picked, 2200);
  avatar2d?.setEmotion({ emotion: picked, gesture: "tilt", intensity: 0.7 });
  avatar3d?.setEmotion({ emotion: picked, gesture: "tilt", intensity: 0.7 });
  setTimeout(() => {
    avatar2d?.setEmotion(state.lastEmotion);
    avatar3d?.setEmotion(state.lastEmotion);
  }, 2200);
  resetIdleLineTimer();

  const busy = state.ttsPlaying || state.recording || Date.now() - state.lastSpeechEndedAt < 3500;
  if (!busy) {
    if (picked === "blush") sfx.playSparkle();
    else if (picked === "pout") sfx.playGrin();
    else sfx.playGiggle();
    if (state.settings?.hoverVoiceEnabled && state.settings?.ttsEnabled) {
      state.lastHoverVoiceAt = Date.now();
      invoke("speak_hover", {
        text,
        emotion: picked,
        volume: Number(state.settings.idleVoiceVolume ?? 65)
      }).catch(() => {});
    }
  }
}

function registerClickCombo() {
  state.clickComboCount += 1;
  clearTimeout(state.clickComboTimer);
  const count = state.clickComboCount;
  state.clickComboTimer = setTimeout(() => {
    state.clickComboCount = 0;
  }, 650);

  if (count >= 2) {
    const key = Math.min(5, count);
    const line = MULTI_CLICK_LINES[key];
    if (line) {
      const fx = key >= 4 ? "angry" : key === 3 ? "heart" : "sparkle";
      speakReactionLine(line.text, line.emotion, fx);
    }
    if (count >= 5) {
      state.clickComboCount = 0;
      clearTimeout(state.clickComboTimer);
    }
    return true;
  }
  return false;
}

function triggerOfflineCue(durationMs = 4000, forcedLine = null, source = "idle") {
  if (windowMode !== "main" || !state.settings) return;
  const line = forcedLine || hoverBag.next();
  const rawExpr = line.emotion && line.emotion !== "neutral"
    ? line.emotion
    : HOVER_EXPRESSIONS[Math.floor(Math.random() * HOVER_EXPRESSIONS.length)];
  // Emotion randomizer linked with idle lines: picks from sprites actually uploaded in the 2D pack
  const expr =
    avatar2d && $("#avatar-2d")?.classList.contains("active")
      ? avatar2d.pickAvailableEmotion(rawExpr)
      : rawExpr;
  const canvas = $("#avatar-2d")?.classList.contains("active") ? $("#avatar-canvas") : $("#vrm-canvas");
  if (canvas) {
    canvas.classList.remove("avatar-bounce");
    void canvas.offsetWidth;
    canvas.classList.add("avatar-bounce");
  }
  avatar2d?.triggerHoverExpression(expr, 2200);
  if (expr !== "blink") {
    avatar2d?.setEmotion({ emotion: expr, gesture: "idle", intensity: 0.55 });
    avatar3d?.setEmotion({ emotion: expr, gesture: "idle", intensity: 0.55 });
    setTimeout(() => {
      avatar2d?.setEmotion(state.lastEmotion);
      avatar3d?.setEmotion(state.lastEmotion);
    }, 2200);
  }
  showWhisperCue(line.displayText, durationMs);
  if (!state.isFullscreenEco) {
    if (expr === "blush") particles?.burst("heart", 2);
    else if (expr === "calm") particles?.burst("sleepy", 1);
    else if (expr === "excited" || expr === "happy") particles?.burst("sparkle", 2);
  }
  // Standalone ambient SFX (giggle, laugh, hum, exhale) even without speaking a full TTS line
  const busyAudio = state.ttsPlaying || state.recording || Date.now() - state.lastSpeechEndedAt < 4500;
  if (!busyAudio) {
    if (source === "hover") {
      if (expr === "blush") sfx.playSparkle();
      else if (Math.random() < 0.55) sfx.playEmotionCue(expr);
      else sfx.playHover();
    } else {
      const r = Math.random();
      if (r < 0.35) sfx.playHum();
      else if (r < 0.65) sfx.playEmotionCue(expr);
      else if (r < 0.85) sfx.playRandomAmbient();
      else sfx.playIdleChime();
    }
    // Randomize idle voice (~65% speak line, ~35% cute SFX + thought bubble only)
    const shouldSpeak = source === "hover" || Math.random() < 0.65;
    if (
      shouldSpeak &&
      state.settings.hoverVoiceEnabled &&
      state.settings.ttsEnabled &&
      line.speakable &&
      Date.now() - state.lastHoverVoiceAt >= 6000
    ) {
      state.lastHoverVoiceAt = Date.now();
      invoke("speak_hover", {
        text: line.text,
        emotion: line.emotion || "happy",
        volume: Number(state.settings.idleVoiceVolume ?? 65)
      }).catch(() => {});
    }
  }
}

function resetIdleLineTimer() {
  clearTimeout(state.idleLineTimer);
  state.idleLineTimer = null;
  if (windowMode !== "main" || !state.settings?.idleLinesEnabled) return;
  const baseMs = Math.max(10, Math.min(300, Number(state.settings.idleLinesIntervalSec) || 30)) * 1000;
  // Natural ±35% jitter so idle cues feel organic instead of rigidly every 30s
  const jitteredMs = Math.round(baseMs * (0.65 + Math.random() * 0.7));
  state.idleLineTimer = setTimeout(() => {
    const typingNow = Date.now() - state.lastTypingAt < 4000
      || /^(INPUT|TEXTAREA)$/.test(document.activeElement?.tagName || "");
    const recentSpeech = Date.now() - state.lastSpeechEndedAt < 5000;
    const recentInteraction = Date.now() - state.lastInteractionAt < 6000;
    if (!typingNow && !state.ttsPlaying && !state.recording && !recentSpeech && !recentInteraction) {
      triggerOfflineCue(4000, null, "idle");
    }
    resetIdleLineTimer();
  }, jitteredMs);
}

function updateProactiveTimer() {
  const enabled = windowMode === "main" && state.settings?.proactivePing;
  if (!enabled) {
    clearInterval(state.proactiveTimer);
    state.proactiveTimer = null;
    return;
  }
  if (state.proactiveTimer) return;
  state.proactiveTimer = setInterval(async () => {
    const settings = state.settings;
    const idleMs = (Number(settings?.proactiveIntervalMinutes) || 4) * 60_000;
    if (!settings?.masterEnabled || Date.now() - state.lastInteractionAt < idleMs
        || state.ttsPlaying || state.recording || state.proactiveBusy) return;
    state.lastInteractionAt = Date.now();
    state.proactiveBusy = true;
    const prompt = "Offer one brief, warm, encouraging check-in. Keep it non-distracting.";
    try {
      if (settings.screenEnabled) await captureObserver(prompt);
      else await send(prompt);
    } finally {
      state.proactiveBusy = false;
    }
  }, 10_000);
}

function showToast(text, duration = 2600) {
  const toast = $("#toast");
  toast.textContent = text;
  toast.classList.remove("hidden");
  clearTimeout(state.toastTimer);
  state.toastTimer = setTimeout(() => toast.classList.add("hidden"), duration);
}

function showMessage(text, kind = "reply") {
  const messages = $("#messages");
  messages.querySelector(".welcome-message")?.remove();
  const bubble = document.createElement("div");
  bubble.className = `message ${kind}`;
  bubble.textContent = text;
  messages.append(bubble);
  messages.scrollTop = messages.scrollHeight;
  if ($("#chat-panel").classList.contains("hidden") && (kind === "reply" || kind === "error")) {
    showToast(text, kind === "error" ? 4000 : 3200);
  }
}

function setStatus(text, active = false) {
  $("#status-text").textContent = text;
  $("#status-dot").classList.toggle("on", active);
}

function setFeedback(selector, message, isError = false) {
  const el = $(selector);
  el.textContent = message;
  el.classList.toggle("error", isError);
}

function updateProviderBadge(telemetry) {
  const badge = $("#provider-badge");
  if (!telemetry) {
    badge.classList.add("hidden");
    return;
  }
  badge.textContent = telemetry.status;
  badge.title = `${telemetry.provider} · ${telemetry.model} (${telemetry.latencyMs}ms)`;
  badge.classList.toggle("fallback", Boolean(telemetry.fallbackUsed));
  badge.classList.remove("hidden");
}

function getStatusFor(profileId) {
  return state.statuses.find((s) => s.profileId === profileId) || null;
}

function paintProfiles() {
  const profiles = state.settings?.apiProfiles || [];
  const routingSelect = $("#routing-mode-select");
  const prefSelect = $("#id-preferred-profile");
  const currentRouting = state.settings?.routingMode || "auto";

  routingSelect.replaceChildren();
  const autoOpt = document.createElement("option");
  autoOpt.value = "auto";
  autoOpt.textContent = "Auto Fallback (Priority)";
  routingSelect.append(autoOpt);

  prefSelect.replaceChildren();
  const nonePref = document.createElement("option");
  nonePref.value = "";
  nonePref.textContent = "Auto (use routing mode)";
  prefSelect.append(nonePref);

  const sorted = [...profiles].sort((a, b) => (a.priority || 10) - (b.priority || 10));
  for (const p of sorted) {
    const rOpt = document.createElement("option");
    rOpt.value = p.id;
    rOpt.textContent = `${p.label} (${p.provider})${p.enabled ? "" : " · off"}`;
    routingSelect.append(rOpt);

    const pOpt = document.createElement("option");
    pOpt.value = p.id;
    pOpt.textContent = `${p.label} (${p.provider})`;
    prefSelect.append(pOpt);
  }
  routingSelect.value = sorted.some((p) => p.id === currentRouting) ? currentRouting : "auto";

  const list = $("#profiles-list");
  list.replaceChildren();
  if (!sorted.length) {
    const empty = document.createElement("p");
    empty.className = "field-help";
    empty.textContent = "No API profiles yet. Add Gemini, Groq, OpenRouter, or a custom endpoint below.";
    list.append(empty);
    return;
  }

  for (const p of sorted) {
    const row = document.createElement("div");
    row.className = `profile-row${p.enabled ? "" : " disabled"}`;

    const st = getStatusFor(p.id);
    const statusText = !p.enabled ? "Disabled" : st?.status || "Idle";
    const statusClass =
      statusText === "OK"
        ? "ok"
        : statusText.includes("Cooldown") || statusText.includes("Error") || statusText.includes("Rate")
          ? "warn"
          : "";

    const top = document.createElement("div");
    top.className = "profile-top";
    const title = document.createElement("span");
    title.className = "profile-title";
    title.textContent = `#${p.priority} · ${p.label}`;
    const pill = document.createElement("span");
    pill.className = `status-pill ${statusClass}`;
    pill.textContent = st?.lastLatencyMs && statusText === "OK" ? `OK · ${st.lastLatencyMs}ms` : statusText;
    top.append(title, pill);

    const meta = document.createElement("div");
    meta.className = "profile-meta";
    meta.textContent = `${p.provider} · ${p.model}${p.supportsVision ? " · Vision" : " · Text"}`;

    const actions = document.createElement("div");
    actions.className = "profile-actions";

    const testBtn = document.createElement("button");
    testBtn.type = "button";
    testBtn.className = "chip-btn";
    testBtn.textContent = "Test Key";
    testBtn.addEventListener("click", async () => {
      testBtn.disabled = true;
      testBtn.textContent = "Testing…";
      setFeedback("#profile-feedback", `Testing ${p.label}…`);
      try {
        const res = await invoke("test_api_profile", { profile: p });
        setFeedback("#profile-feedback", `${p.label}: ${res.message}`, !res.ok);
        state.statuses = await invoke("get_llm_statuses");
        paintProfiles();
      } catch (err) {
        setFeedback("#profile-feedback", String(err), true);
        testBtn.disabled = false;
        testBtn.textContent = "Test Key";
      }
    });

    const toggleBtn = document.createElement("button");
    toggleBtn.type = "button";
    toggleBtn.className = "chip-btn";
    toggleBtn.textContent = p.enabled ? "Disable" : "Enable";
    toggleBtn.addEventListener("click", async () => {
      p.enabled = !p.enabled;
      await persistCurrentSettings({ apiProfiles: state.settings.apiProfiles });
      state.statuses = await invoke("get_llm_statuses");
      paintProfiles();
    });

    const editBtn = document.createElement("button");
    editBtn.type = "button";
    editBtn.className = "chip-btn";
    editBtn.textContent = "Edit";
    editBtn.addEventListener("click", () => loadProfileIntoForm(p));

    const delBtn = document.createElement("button");
    delBtn.type = "button";
    delBtn.className = "chip-btn danger";
    delBtn.textContent = "Delete";
    delBtn.addEventListener("click", async () => {
      state.settings.apiProfiles = state.settings.apiProfiles.filter((item) => item.id !== p.id);
      if (state.settings.routingMode === p.id) state.settings.routingMode = "auto";
      if (state.editingProfileId === p.id) resetProfileForm();
      await persistCurrentSettings({
        apiProfiles: state.settings.apiProfiles,
        routingMode: state.settings.routingMode
      });
      paintProfiles();
    });

    actions.append(testBtn, toggleBtn, editBtn, delBtn);
    row.append(top, meta, actions);
    list.append(row);
  }
}

function applyProviderDefaults(provider) {
  const def = PROVIDER_DEFAULTS[provider] || PROVIDER_DEFAULTS.openai_compatible;
  $("#prof-base-url").value = def.baseUrl;
  $("#prof-model").value = def.model;
  $("#prof-thinking").value = def.thinkingLevel;
  $("#prof-vision").checked = def.vision;
  const suggestions = $("#provider-model-options");
  suggestions.replaceChildren();
  const models = provider === "groq"
    ? ["openai/gpt-oss-20b", "qwen/qwen3.8-27b"]
    : [];
  for (const model of models) {
    const option = document.createElement("option");
    option.value = model;
    suggestions.append(option);
  }
}

function resetProfileForm() {
  state.editingProfileId = null;
  $("#profile-form-title").textContent = "Add API profile";
  $("#prof-save-btn").textContent = "Add profile";
  $("#prof-cancel-btn").classList.add("hidden");
  $("#prof-label").value = "";
  $("#prof-provider").value = "groq";
  $("#prof-key").value = "";
  $("#prof-priority").value = String((state.settings?.apiProfiles?.length || 0) + 1);
  $("#prof-enabled").checked = true;
  applyProviderDefaults("groq");
}

function loadProfileIntoForm(profile) {
  state.editingProfileId = profile.id;
  $("#profile-form-title").textContent = `Edit: ${profile.label}`;
  $("#prof-save-btn").textContent = "Update profile";
  $("#prof-cancel-btn").classList.remove("hidden");
  $("#prof-label").value = profile.label;
  $("#prof-provider").value = profile.provider;
  $("#prof-key").value = profile.apiKey || "";
  $("#prof-base-url").value = profile.baseUrl || "";
  $("#prof-model").value = profile.model || "";
  $("#prof-thinking").value = profile.thinkingLevel || "";
  $("#prof-priority").value = String(profile.priority || 1);
  $("#prof-vision").checked = Boolean(profile.supportsVision);
  $("#prof-enabled").checked = Boolean(profile.enabled);
}

function paintIdentities() {
  const identities = state.settings?.identities || [];
  const activeId = state.settings?.activeIdentityId;

  for (const sel of [$("#identity-select"), $("#dock-identity-select")]) {
    sel.replaceChildren();
    for (const id of identities) {
      const opt = document.createElement("option");
      opt.value = id.id;
      opt.textContent = id.name;
      sel.append(opt);
    }
    if (identities.some((i) => i.id === activeId)) sel.value = activeId;
  }

  const linkedSel = $("#id-linked-model");
  linkedSel.replaceChildren();
  const noneModel = document.createElement("option");
  noneModel.value = "";
  noneModel.textContent = "None (keep current)";
  linkedSel.append(noneModel);
  for (const m of state.models) {
    const opt = document.createElement("option");
    opt.value = m.id;
    opt.textContent = `${m.kind === "3d" ? "3D" : "2D"} · ${m.name}`;
    linkedSel.append(opt);
  }

  if (!state.creatingIdentity) {
    const active = identities.find((i) => i.id === activeId) || identities[0];
    if (active) loadIdentityIntoForm(active);
  }
}

function loadIdentityIntoForm(identity) {
  state.creatingIdentity = false;
  $("#id-name").value = identity.name || "";
  $("#id-emotion").value = identity.defaultEmotion || "neutral";
  $("#id-role").value = identity.role || "";
  $("#id-style").value = identity.speakingStyle || "";
  $("#id-prompt").value = identity.systemPrompt || "";
  $("#id-linked-model").value = identity.linkedModel || "";
  $("#id-preferred-profile").value = identity.preferredProfileId || "";
}

async function switchActiveIdentity(identityId) {
  const identity = state.settings.identities.find((i) => i.id === identityId);
  if (!identity) return;
  state.creatingIdentity = false;
  const patch = { activeIdentityId: identity.id };
  if (identity.linkedModel && state.models.some((m) => m.id === identity.linkedModel)) {
    state.activeModel = identity.linkedModel;
    patch.selectedModel = identity.linkedModel;
    patch.mode = identity.linkedModel.startsWith("3d:") ? "3d" : "2d";
    $("#mode-select").value = patch.mode;
    $("#model-select").value = identity.linkedModel;
    await apply2DPack(identity.linkedModel);
    updateMode();
  }
  await persistCurrentSettings(patch);
  avatar2d?.setEmotion({ emotion: identity.defaultEmotion || "neutral", gesture: "idle", intensity: 0.4 });
  paintIdentities();
  await loadMemoryFacts();
  showToast(`Identity: ${identity.name}`);
}

async function loadMemoryFacts() {
  if (windowMode !== "settings" || !state.settings?.activeIdentityId) return;
  state.memoryFacts = await invoke("get_memory", {
    identityId: state.settings.activeIdentityId
  });
  paintMemoryFacts();
}

function paintMemoryFacts() {
  const list = $("#memory-facts");
  if (!list) return;
  list.replaceChildren();
  state.memoryFacts.forEach((fact, index) => {
    const row = document.createElement("div");
    row.className = "memory-row";
    const text = document.createElement("span");
    text.textContent = fact;
    const remove = document.createElement("button");
    remove.type = "button";
    remove.dataset.memoryIndex = String(index);
    remove.textContent = "×";
    remove.setAttribute("aria-label", `Delete memory fact ${index + 1}`);
    row.append(text, remove);
    list.append(row);
  });
}

async function loadTtsOptions() {
  if (windowMode !== "settings") return;
  try {
    const [voices, outputs] = await Promise.all([
      invoke("list_tts_voices"),
      invoke("list_audio_outputs")
    ]);
    const voiceSel = $("#tts-voice-select");
    voiceSel.replaceChildren();
    for (const preset of [
      { value: "en-US-AriaNeural", label: "Aria Neural (English US)" },
      { value: "en-US-JennyNeural", label: "Jenny Neural (English US)" },
      { value: "en-US-AvaMultilingualNeural", label: "Ava Multilingual (English US)" },
      { value: "en-GB-LibbyNeural", label: "Libby Neural (English UK)" },
      { value: "en-GB-SoniaNeural", label: "Sonia Neural (English UK)" },
      { value: "ja-JP-NanamiNeural", label: "Nanami Neural (Japanese)" },
      { value: "female", label: "Female (SAPI Auto)" },
      { value: "male", label: "Male (SAPI Auto)" }
    ]) {
      const opt = document.createElement("option");
      opt.value = preset.value;
      opt.textContent = preset.label;
      voiceSel.append(opt);
    }
    for (const v of voices || []) {
      const opt = document.createElement("option");
      opt.value = v.name;
      opt.textContent = `${v.name} (${v.gender}, ${v.culture})`;
      voiceSel.append(opt);
    }
    const desiredVoice = state.settings?.ttsVoice || "en-US-AriaNeural";
    voiceSel.value = Array.from(voiceSel.options).some((o) => o.value === desiredVoice)
      ? desiredVoice
      : "en-US-AriaNeural";

    const outSel = $("#tts-output-select");
    outSel.replaceChildren();
    for (const d of outputs || []) {
      const opt = document.createElement("option");
      opt.value = d.id;
      opt.textContent = d.name;
      outSel.append(opt);
    }
    const desiredOut = state.settings?.ttsOutputDevice || "default";
    outSel.value = Array.from(outSel.options).some((o) => o.value === desiredOut)
      ? desiredOut
      : "default";
  } catch (err) {
    setFeedback("#tts-feedback", String(err), true);
  }
}

async function loadMicOptions() {
  if (windowMode !== "settings") return;
  const select = $("#mic-device-select");
  try {
    const devices = await invoke("list_microphones");
    select.replaceChildren();
    for (const device of devices || []) {
      const option = document.createElement("option");
      option.value = device.id;
      option.textContent = device.isDefault && device.id !== "default"
        ? `${device.name} (System Default)`
        : device.name;
      select.append(option);
    }
    const desired = state.settings?.micDeviceId || "default";
    select.value = Array.from(select.options).some((option) => option.value === desired)
      ? desired
      : "default";
    if (desired !== "default" && select.value === "default") {
      setFeedback("#mic-feedback", "Saved microphone is unavailable; using System Default.", true);
    }
  } catch (error) {
    setFeedback("#mic-feedback", String(error), true);
  }
}

function paintState() {
  const s = state.settings;
  if (!s) return;

  $("#master-toggle").setAttribute("aria-pressed", String(s.masterEnabled));
  $("#power-label").textContent = s.masterEnabled ? "Companion is on" : "Turn on companion";
  document.querySelectorAll(".privacy-toggle").forEach((btn) => {
    const enabled = s.masterEnabled && s[`${btn.dataset.privacy}Enabled`];
    btn.setAttribute("aria-pressed", String(Boolean(enabled)));
    btn.disabled = !s.masterEnabled;
  });

  $("#lock-layout-check").checked = Boolean(s.layoutLocked);
  $("#click-through-check").checked = Boolean(s.clickThrough);
  $("#tts-enabled-check").checked = s.ttsEnabled !== false;
  if ($("#hover-voice-check")) $("#hover-voice-check").checked = s.hoverVoiceEnabled !== false;
  const idleVol = Math.max(0, Math.min(100, Number(s.idleVoiceVolume ?? 65)));
  if ($("#idle-volume-slider")) $("#idle-volume-slider").value = String(idleVol);
  if ($("#idle-volume-value")) $("#idle-volume-value").textContent = `${idleVol}%`;
  const sfxEnabled = s.sfxEnabled !== false;
  const sfxVol = Math.max(0, Math.min(100, Number(s.sfxVolume ?? 55)));
  if ($("#sfx-enabled-check")) $("#sfx-enabled-check").checked = sfxEnabled;
  if ($("#sfx-volume-slider")) $("#sfx-volume-slider").value = String(sfxVol);
  if ($("#sfx-volume-value")) $("#sfx-volume-value").textContent = `${sfxVol}%`;
  sfx.configure({ enabled: sfxEnabled, volumePercent: sfxVol });
  if ($("#idle-lines-check")) $("#idle-lines-check").checked = s.idleLinesEnabled !== false;
  const idleSecs = Math.max(10, Math.min(120, Number(s.idleLinesIntervalSec) || 30));
  if ($("#idle-interval-slider")) $("#idle-interval-slider").value = String(idleSecs);
  if ($("#idle-interval-value")) $("#idle-interval-value").textContent = `${idleSecs} sec`;
  const activeCats = Array.isArray(s.idleLineCategories) && s.idleLineCategories.length
    ? s.idleLineCategories
    : DEFAULT_IDLE_CATEGORIES;
  hoverBag.setCategories(activeCats);
  document.querySelectorAll(".idle-cat-check").forEach((box) => {
    box.checked = activeCats.includes(box.value);
  });
  resetIdleLineTimer();
  $("#proactive-ping-check").checked = Boolean(s.proactivePing);
  $("#proactive-interval-slider").value = String(s.proactiveIntervalMinutes ?? 4);
  $("#proactive-interval-value").textContent = `${s.proactiveIntervalMinutes ?? 4} min`;
  $("#tts-engine-select").value = s.ttsEngine || "edge";
  if ($("#tts-mode-select")) $("#tts-mode-select").value = s.ttsMode || "auto";
  if ($("#kokoro-voice-select")) $("#kokoro-voice-select").value = s.kokoroVoice || "af_heart";
  if ($("#gaming-mode-check")) $("#gaming-mode-check").checked = Boolean(s.gamingMode);
  if ($("#ollama-autostart-check")) $("#ollama-autostart-check").checked = Boolean(s.ollamaAutostart);
  if ($("#ollama-path-input") && document.activeElement !== $("#ollama-path-input")) {
    $("#ollama-path-input").value = s.ollamaPath || "";
  }
  const vibeVal = s.ttsVibe || "default";
  if ($("#tts-vibe-select")) $("#tts-vibe-select").value = vibeVal;
  if ($("#deep-sultry-check")) $("#deep-sultry-check").checked = vibeVal === "sultry";
  $("#piper-executable").value = s.ttsPiperExecutable || "";
  $("#piper-model").value = s.ttsPiperModel || "";
  $("#tts-rate-slider").value = String(s.ttsRate ?? 0);
  $("#tts-rate-value").textContent = `${s.ttsRate ?? 0}%`;
  $("#tts-pitch-slider").value = String(s.ttsPitch ?? 0);
  $("#tts-pitch-value").textContent = String(s.ttsPitch ?? 0);
  $("#lip-sensitivity-slider").value = String(s.lipSyncSensitivity ?? 100);
  $("#lip-sensitivity-value").textContent = `${s.lipSyncSensitivity ?? 100}%`;
  $("#mouth-delay-slider").value = String(s.mouthDelayMs ?? 0);
  $("#mouth-delay-value").textContent = `${s.mouthDelayMs ?? 0} ms`;
  $("#continuous-listening-check").checked = Boolean(s.continuousListening);
  $("#mic-sensitivity-slider").value = String(s.micSensitivity ?? 6);
  $("#mic-sensitivity-value").textContent = String(s.micSensitivity ?? 6);
  $("#silence-timeout-slider").value = String(s.silenceTimeoutMs ?? 900);
  $("#silence-timeout-value").textContent = `${s.silenceTimeoutMs ?? 900} ms`;
  const chatOpacity = Number(s.chatOpacity ?? 90);
  const avatarOpacity = Number(s.avatarOpacity ?? 100);
  const glassOpacity = Number(s.glassOpacity ?? 90);
  const glassBlur = Number(s.glassBlur ?? 12);
  $("#chat-opacity-slider").value = String(chatOpacity);
  $("#avatar-opacity-slider").value = String(avatarOpacity);
  $("#glass-opacity-slider").value = String(glassOpacity);
  $("#glass-blur-slider").value = String(glassBlur);
  $("#chat-opacity-value").textContent = `${chatOpacity}%`;
  $("#avatar-opacity-value").textContent = `${avatarOpacity}%`;
  $("#glass-opacity-value").textContent = `${glassOpacity}%`;
  $("#glass-blur-value").textContent = `${glassBlur}px`;
  document.documentElement.style.setProperty("--chat-opacity", String(chatOpacity / 100));
  document.documentElement.style.setProperty("--avatar-opacity", String(avatarOpacity / 100));
  document.documentElement.style.setProperty("--glass-opacity", String(glassOpacity / 100));
  document.documentElement.style.setProperty("--glass-blur", `${glassBlur}px`);
  $("#ptt-key-select").value = s.pushToTalkKey || "ControlRight";
  const scalePct = Math.round((Number(s.avatarScale) || 1) * 100);
  $("#scale-slider").value = String(scalePct);
  $("#scale-value").textContent = `${scalePct}%`;
  avatar2d?.setScale(Number(s.avatarScale) || 1);
  avatar2d?.setQuality(s.avatarQuality || "med", Number(s.fpsCap) || 30);
  avatar3d?.setQuality(s.avatarQuality || "med", Number(s.fpsCap) || 30);
  avatar3d?.setDarkGlow(Boolean(s.darkGlowMode));
  avatar3d?.setSitting(Boolean(s.taskbarSitEnabled) && !state.isFullscreenEco && window.screenY > window.screen.availHeight - window.outerHeight - 60);
  if ($("#quality-select")) $("#quality-select").value = s.avatarQuality || "med";
  if ($("#smart-eco-check")) $("#smart-eco-check").checked = s.smartEcoMode !== false;
  if ($("#app-reactions-check")) $("#app-reactions-check").checked = s.activeAppReactions !== false;
  if ($("#dark-glow-check")) $("#dark-glow-check").checked = Boolean(s.darkGlowMode);
  if ($("#music-reactive-check")) $("#music-reactive-check").checked = Boolean(s.musicReactive);
  if ($("#taskbar-sit-check")) $("#taskbar-sit-check").checked = Boolean(s.taskbarSitEnabled);
  if ($("#pomodoro-check")) $("#pomodoro-check").checked = Boolean(s.pomodoroEnabled);
  const pomMin = Math.max(5, Math.min(120, Number(s.pomodoroMinutes) || 45));
  if ($("#pomodoro-slider")) $("#pomodoro-slider").value = String(pomMin);
  if ($("#pomodoro-value")) $("#pomodoro-value").textContent = `${pomMin} min`;
  updatePomodoroTimer();

  $("#stage").classList.toggle("locked", Boolean(s.layoutLocked));
  if (s.layoutLocked) {
    state.resizeMode = false;
    state.moveMode = false;
  }
  $("#stage").classList.toggle("moving", state.moveMode && !s.layoutLocked);
  $("#resize-overlay").classList.toggle("hidden", !state.resizeMode || Boolean(s.layoutLocked));
  $("#move-overlay")?.classList.toggle("hidden", !state.moveMode || Boolean(s.layoutLocked));

  const chatOpen = !$("#chat-panel").classList.contains("hidden");
  $("#menu-chat-state").textContent = chatOpen ? "Hide" : "Open";
  $("#menu-master-state").textContent = s.masterEnabled ? "On" : "Off";
  $("#menu-master-state").classList.toggle("on", s.masterEnabled);
  $("#menu-listening-state").textContent = s.continuousListening ? "On" : "Off";
  $("#menu-listening-state").classList.toggle("on", Boolean(s.continuousListening));
  $("#menu-compact-state").textContent = s.compactDock ? "On" : "Off";
  $("#menu-compact-state").classList.toggle("on", Boolean(s.compactDock));
  document.body.classList.toggle("compact-dock", Boolean(s.compactDock));
  if ($("#menu-move-state")) {
    $("#menu-move-state").textContent = state.moveMode ? "On" : "Off";
    $("#menu-move-state").classList.toggle("on", state.moveMode);
    $("#menu-move-btn").disabled = Boolean(s.layoutLocked);
  }
  $("#menu-resize-state").textContent = state.resizeMode ? "On" : "Off";
  $("#menu-resize-state").classList.toggle("on", state.resizeMode);
  $("#menu-resize-btn").disabled = Boolean(s.layoutLocked);
  $("#menu-lock-state").textContent = s.layoutLocked ? "On" : "Off";
  $("#menu-lock-state").classList.toggle("on", Boolean(s.layoutLocked));
  if ($("#menu-flip-state")) {
    const flipped = Boolean(avatar2d?.flipX);
    $("#menu-flip-state").textContent = flipped ? "On" : "Off";
    $("#menu-flip-state").classList.toggle("on", flipped);
  }
  if ($("#menu-chibi-state")) {
    const chibi = Boolean(avatar2d?.chibiMode || avatar3d?.chibiMode);
    $("#menu-chibi-state").textContent = chibi ? "On" : "Off";
    $("#menu-chibi-state").classList.toggle("on", chibi);
  }
  $("#menu-ct-state").textContent = s.clickThrough ? "On" : "Off";
  $("#menu-ct-state").classList.toggle("on", Boolean(s.clickThrough));
  avatar2d?.setCursorDisabled(Boolean(s.clickThrough));

  setStatus(s.masterEnabled ? "Ready when you are" : "Companion off", s.masterEnabled);
  updateProactiveTimer();
}

function updateMode() {
  if (windowMode !== "main") return;
  const is3d = state.settings.mode === "3d" && state.activeModel.startsWith("3d:");
  $("#avatar-2d").classList.toggle("active", !is3d);
  $("#avatar-3d").classList.toggle("active", is3d);
  if (!is3d) {
    avatar3d?.dispose();
    avatar2d?.start();
  } else {
    avatar2d?.stop();
    loadSelectedModel().catch((error) => showMessage(error.message || String(error), "error"));
  }
}

async function loadSelectedModel() {
  if (!state.activeModel.startsWith("3d:") || state.settings.mode !== "3d") return;
  if (!avatar3d) {
    const { Avatar3D } = await import("./renderer3d.js");
    avatar3d = new Avatar3D($("#vrm-canvas"), {
      onInteract: ({ zone, active }) => {
        if (zone === "head") {
          if (!state.ttsPlaying) sfx.playSparkle();
          if (!state.isFullscreenEco) particles?.burst("heart", 3);
          showWhisperCue("*headpat* (⁄ ⁄>⁄ ▽ ⁄<⁄ ⁄)", 2800);
          resetIdleLineTimer();
        } else if (zone === "flustered") {
          if (!state.ttsPlaying) sfx.playGiggle();
          if (!state.isFullscreenEco) particles?.burst("angry", 2);
          showWhisperCue("H-hey! Too many taps! >_<", 2800);
          resetIdleLineTimer();
        } else if (zone === "chibi") {
          if (!state.ttsPlaying) sfx.playSparkle();
          if (!state.isFullscreenEco) particles?.burst("sparkle", 4);
          showWhisperCue(active ? "Chibi mode! ✨" : "Back to normal~", 2500);
        } else if (zone === "dangle") {
          if (!state.ttsPlaying) sfx.playSurprised();
          if (!state.isFullscreenEco) particles?.burst("surprise", 1);
        } else if (zone === "arm") {
          if (!state.ttsPlaying) sfx.playHover();
        } else if (zone === "torso") {
          if (!state.ttsPlaying) sfx.playBoop();
          if (!state.isFullscreenEco) particles?.burst("sparkle", 2);
          showWhisperCue("*boop*", 2200);
          resetIdleLineTimer();
        }
      }
    });
  }
  const data = await invoke("read_vrm", { modelId: state.activeModel });
  await avatar3d.load(data, Number(state.settings.fpsCap) || 30, state.settings.avatarQuality || "med");
}

async function apply2DPack(modelId) {
  if (windowMode !== "main" || !avatar2d) return;
  if (modelId === "default") {
    await avatar2d.setPack(DEFAULT_AVATAR_PACK);
    return;
  }
  if (modelId.startsWith("2d:")) {
    const pack = await invoke("model_pack", { modelId });
    await avatar2d.setPack(pack || DEFAULT_AVATAR_PACK);
    return;
  }
  await avatar2d.setPack(DEFAULT_AVATAR_PACK);
}

async function refreshModels(preferredId = null) {
  state.models = await invoke("list_models");
  const select = $("#model-select");
  select.replaceChildren();
  for (const model of state.models) {
    const option = document.createElement("option");
    option.value = model.id;
    option.textContent = `${model.kind === "3d" ? "3D" : "2D"} · ${model.name}`;
    select.append(option);
  }
  const requested = preferredId || state.settings.selectedModel || "default";
  state.activeModel = state.models.some((model) => model.id === requested) ? requested : "default";
  select.value = state.activeModel;
  try {
    await apply2DPack(state.activeModel);
  } catch (error) {
    showMessage(String(error), "error");
    state.activeModel = "default";
    state.settings.selectedModel = "default";
    select.value = "default";
    await avatar2d.setPack(DEFAULT_AVATAR_PACK);
  }
  paintIdentities();
  updateMode();
}

function updateScreenTimer() {
  clearInterval(state.screenTimer);
  state.screenTimer = null;
  if (!state.settings.masterEnabled || !state.settings.screenEnabled) return;
  state.screenTimer = setInterval(
    () => captureObserver("A brief, supportive game check-in, please."),
    Number(state.settings.screenshotInterval) * 1000
  );
}

async function captureObserver(text) {
  if (!state.settings.masterEnabled || !state.settings.screenEnabled) return;
  try {
    showWhisperCue("*watching screen*");
    const imageBase64 = await invoke("capture_screen");
    await send(text, { imageBase64, screenContext: true });
  } catch (error) {
    showMessage(String(error), "error");
  }
}

async function send(text, extras = {}) {
  const cleanText = text.trim();
  state.lastInteractionAt = Date.now();
  if (!cleanText && !extras.audioBase64 && !extras.imageBase64) return false;
  if (!state.settings.masterEnabled) {
    showMessage("Turn on Companion first (right-click → Companion).", "error");
    return false;
  }
  const resumeHandsFree = Boolean(state.settings.continuousListening && state.recording && !extras.audioBase64);
  if (cleanText) showWhisperCue("thinking…");
  if (cleanText) showMessage(cleanText, "user");
  resetIdleLineTimer();
  setStatus("Thinking…", true);
  try {
    if (resumeHandsFree) {
      clearTimeout(state.continuousTimer);
      await invoke("discard_mic");
      state.recording = false;
    }
    let imageBase64 = extras.imageBase64 || null;
    if (!imageBase64 && state.settings.cameraEnabled) imageBase64 = await invoke("capture_camera");
    await invoke("send_message", {
      input: {
        text: cleanText || (extras.audioBase64 ? "Please listen and reply naturally." : ""),
        audioBase64: extras.audioBase64 || null,
        imageBase64,
        screenContext: Boolean(extras.screenContext)
      }
    });
    setStatus("Ready when you are", true);
    if (resumeHandsFree && !state.settings.ttsEnabled) await invoke("start_mic");
    return true;
  } catch (error) {
    showMessage(String(error), "error");
    setStatus("Ready when you are", true);
    if (resumeHandsFree && state.settings.continuousListening
        && state.settings.masterEnabled && state.settings.micEnabled) {
      invoke("start_mic").catch((startError) => showMessage(String(startError), "error"));
    }
    return false;
  }
}

async function finishContinuousUtterance() {
  if (windowMode !== "main" || !state.settings?.continuousListening || !state.recording) return;
  try {
    const audioBase64 = await invoke("stop_mic");
    state.recording = false;
    const sent = await send("", { audioBase64 });
    if ((!sent || !state.settings.ttsEnabled) && state.settings.continuousListening
        && state.settings.masterEnabled && state.settings.micEnabled) {
      await invoke("start_mic");
    }
  } catch (error) {
    showMessage(String(error), "error");
    if (state.settings.continuousListening && state.settings.masterEnabled && state.settings.micEnabled) {
      invoke("start_mic").catch((startError) => showMessage(String(startError), "error"));
    }
  }
}

async function persistCurrentSettings(patch = {}) {
  const updated = { ...state.settings, ...patch };
  await invoke("save_settings", { settings: updated });
  state.settings = updated;
  paintState();
  return updated;
}

function readFileAsBase64(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error(`Could not read ${file.name}`));
    reader.readAsDataURL(file);
  });
}

// Context menu helpers
function hideContextMenu() {
  if (windowMode === "menu") {
    invoke("close_context_menu").catch(() => {});
    return;
  }
  $("#context-menu").classList.add("hidden");
}

function showContextMenu(x, y, screenX = x, screenY = y) {
  if (windowMode === "main") {
    invoke("open_context_menu", { x: screenX, y: screenY }).catch(() => {
      paintState();
      const menu = $("#context-menu");
      menu.classList.remove("hidden");
      const maxX = Math.max(4, window.innerWidth - menu.offsetWidth - 6);
      const maxY = Math.max(4, window.innerHeight - menu.offsetHeight - 6);
      menu.style.left = `${Math.min(x, maxX)}px`;
      menu.style.top = `${Math.min(y, maxY)}px`;
    });
    return;
  }
  paintState();
  const menu = $("#context-menu");
  menu.classList.remove("hidden");
  const maxX = Math.max(4, window.innerWidth - menu.offsetWidth - 6);
  const maxY = Math.max(4, window.innerHeight - menu.offsetHeight - 6);
  menu.style.left = `${Math.min(x, maxX)}px`;
  menu.style.top = `${Math.min(y, maxY)}px`;
}

$("#stage").addEventListener("pointerenter", (event) => {
  if (windowMode !== "main" || !state.settings || state.settings.clickThrough) return;
  if (event.target.closest(".context-menu, .chat-panel, .overlay, .resize-handle")) return;
  clearTimeout(state.longHoverTimer);
  state.longHoverTimer = setTimeout(() => {
    if (windowMode !== "main" || !state.settings || state.settings.clickThrough) return;
    const pick = LONG_HOVER_LINES[Math.floor(Math.random() * LONG_HOVER_LINES.length)];
    speakReactionLine(pick.text, pick.emotion, "heart");
  }, 5000);
  const now = Date.now();
  if (now - state.lastHoverAt < 4500 || state.ttsPlaying || state.recording) return;
  state.lastHoverAt = now;
  resetIdleLineTimer();
  triggerOfflineCue(4000, null, "hover");
});

// Stage interactions: drag, right-click menu, wheel scale
$("#stage").addEventListener("pointermove", (event) => {
  if (windowMode !== "main" || !state.settings || state.settings.clickThrough) {
    $("#blush-layer")?.classList.remove("active");
    return;
  }
  const rect = $("#stage").getBoundingClientRect();
  const ny = rect.height > 0 ? (event.clientY - rect.top) / rect.height : 0;
  const nx = rect.width > 0 ? (event.clientX - rect.left) / rect.width : 0;
  const inMid = ny > 0.36 && ny < 0.78 && nx > 0.2 && nx < 0.8 && !event.target.closest(".context-menu, .chat-panel, .overlay");
  $("#blush-layer")?.classList.toggle("active", inMid);
  avatar2d?.updatePointer(event.clientX, event.clientY);
  avatar3d?.updatePointer(event.clientX, event.clientY);
});

$("#stage").addEventListener("pointerleave", () => {
  clearTimeout(state.longHoverTimer);
  state.longHoverTimer = null;
  $("#blush-layer")?.classList.remove("active");
});

window.addEventListener("pointerup", () => {
  avatar3d?.handlePointerUp();
  avatar3d?.setDragging(false);
});

$("#stage").addEventListener("pointerdown", (event) => {
  if (event.button === 0 && !event.target.closest(".resize-handle, #resize-done, #move-done, .chat-panel, .overlay, .context-menu")) {
    hideContextMenu();
    if (state.moveMode && state.settings && !state.settings.layoutLocked) {
      windowApi.startDragging();
      return;
    }
    if (event.target.closest("#vrm-canvas") && avatar3d && !state.settings?.clickThrough) {
      const grabbed = avatar3d.handlePointerDown(event.clientX, event.clientY);
      if (grabbed) {
        return;
      }
    }
    if (event.target.closest("#avatar-canvas, #vrm-canvas") && !state.settings.clickThrough) {
      const now = Date.now();
      event.target.classList.remove("avatar-bounce");
      void event.target.offsetWidth;
      event.target.classList.add("avatar-bounce");
      const comboFired = registerClickCombo();
      if (!comboFired && now - state.lastBoopAt > 400) {
        state.lastBoopAt = now;
        showWhisperCue("*boop*");
        sfx.playBoop();
      }
      resetIdleLineTimer();
      const boopExpr =
        avatar2d && $("#avatar-2d")?.classList.contains("active")
          ? avatar2d.pickAvailableEmotion(["surprised", "wink", "excited", "blush"][Math.floor(Math.random() * 4)])
          : "blush";
      avatar2d?.triggerHoverExpression(boopExpr, 900);
      avatar2d?.setEmotion({ emotion: boopExpr, gesture: "idle", intensity: 0.5 });
      avatar3d?.setEmotion({ emotion: boopExpr, gesture: "idle", intensity: 0.5 });
      setTimeout(() => {
        avatar2d?.setEmotion(state.lastEmotion);
        avatar3d?.setEmotion(state.lastEmotion);
      }, 900);
    }
    if (state.settings && !state.settings.layoutLocked && !state.resizeMode) {
      avatar3d?.setDragging(true);
      windowApi.startDragging();
    }
  }
});

$("#stage").addEventListener("contextmenu", (event) => {
  event.preventDefault();
  showContextMenu(event.clientX, event.clientY, event.screenX, event.screenY);
});

$("#stage").addEventListener(
  "wheel",
  (event) => {
    if (!state.settings || state.settings.layoutLocked) return;
    event.preventDefault();
    const step = event.deltaY < 0 ? 0.05 : -0.05;
    const nextScale = Math.max(0.5, Math.min(1.8, Math.round(((state.settings.avatarScale || 1) + step) * 100) / 100));
    state.settings.avatarScale = nextScale;
    paintState();
    persistCurrentSettings({ avatarScale: nextScale }).catch(() => {});
  },
  { passive: false }
);

window.addEventListener("pointerdown", (event) => {
  if (!event.target.closest("#context-menu")) hideContextMenu();
});
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    hideContextMenu();
    if (state.resizeMode || state.moveMode) {
      state.resizeMode = false;
      state.moveMode = false;
      paintState();
    }
  }
});
window.addEventListener("resize", () => avatar2d?.draw());

// Resize corner handles
document.querySelectorAll(".resize-handle").forEach((handle) => {
  handle.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    event.stopPropagation();
    if (state.settings?.layoutLocked) return;
    windowApi.startResizeDragging(handle.dataset.resize);
  });
});
$("#resize-done").addEventListener("click", () => {
  state.resizeMode = false;
  paintState();
});
$("#move-done")?.addEventListener("click", () => {
  state.moveMode = false;
  paintState();
});

// Context menu actions
$("#context-menu").addEventListener("click", async (event) => {
  const button = event.target.closest("button[data-action]");
  if (!button || button.disabled) return;
  const action = button.dataset.action;
  hideContextMenu();

  if (action === "toggle-chat") {
    invoke("open_window", { label: "chat" }).catch((err) => showToast(String(err), 3500));
  } else if (action === "open-settings") {
    invoke("open_window", { label: "settings" }).catch((err) => showToast(String(err), 3500));
  } else if (action === "toggle-master") {
    const enabled = !state.settings.masterEnabled;
    try {
      state.settings = await invoke("set_privacy", {
        masterEnabled: enabled,
        micEnabled: enabled && state.settings.micEnabled,
        cameraEnabled: enabled && state.settings.cameraEnabled,
        screenEnabled: enabled && state.settings.screenEnabled
      });
      paintState();
      updateScreenTimer();
      showToast(enabled ? "Companion on" : "Companion off");
    } catch (error) { showMessage(String(error), "error"); }
  } else if (action === "toggle-listening") {
    try {
      state.settings = await invoke("set_continuous_listening", {
        enabled: !state.settings.continuousListening
      });
      paintState();
      showToast(state.settings.continuousListening
        ? "Continuous Listening enabled"
        : "Continuous Listening disabled");
    } catch (error) {
      showMessage(String(error), "error");
    }
  } else if (action === "toggle-compact") {
    try {
      await persistCurrentSettings({ compactDock: !state.settings.compactDock });
      showToast(state.settings.compactDock ? "Compact gaming mode on" : "Compact gaming mode off");
    } catch (error) {
      showMessage(String(error), "error");
    }
  } else if (action === "toggle-move") {
    if (windowMode === "menu") {
      emit("menu-action", { action });
      return;
    }
    if (state.settings.layoutLocked) return;
    state.moveMode = !state.moveMode;
    if (state.moveMode) state.resizeMode = false;
    paintState();
    if (state.moveMode) showToast("Drag anywhere to move · Esc when done");
  } else if (action === "toggle-resize") {
    if (windowMode === "menu") {
      emit("menu-action", { action });
      return;
    }
    if (state.settings.layoutLocked) return;
    state.resizeMode = !state.resizeMode;
    if (state.resizeMode) state.moveMode = false;
    paintState();
    if (state.resizeMode) showToast("Drag corners to resize or scroll to scale");
  } else if (action === "toggle-flip") {
    if (windowMode === "menu") {
      emit("menu-action", { action });
      return;
    }
    avatar2d?.setFlipX(!avatar2d.flipX);
    paintState();
    showToast(avatar2d?.flipX ? "Flipped horizontally" : "Normal orientation");
  } else if (action === "toggle-chibi") {
    if (windowMode === "menu") {
      emit("menu-action", { action });
      return;
    }
    if (avatar2d) avatar2d.toggleChibi();
    if (avatar3d) avatar3d.toggleChibi();
    paintState();
  } else if (action === "toggle-lock") {
    const locked = !state.settings.layoutLocked;
    try {
      await persistCurrentSettings({ layoutLocked: locked });
      showToast(locked ? "Layout locked" : "Layout unlocked");
    } catch (error) { showMessage(String(error), "error"); }
  } else if (action === "toggle-click-through") {
    const enabled = !state.settings.clickThrough;
    try {
      await invoke("set_click_through", { enabled });
      state.settings.clickThrough = enabled;
      paintState();
      showToast(enabled ? "Click-through on (F9 to undo)" : "Click-through off");
    } catch (error) { showMessage(String(error), "error"); }
  } else if (action === "close-app") {
    if (windowMode === "menu") {
      emit("menu-action", { action });
      return;
    }
    windowApi.close();
  }
});

// Chat panel controls (draggable top bar)
$(".panel-bar")?.addEventListener("pointerdown", (event) => {
  if (event.button === 0 && !event.target.closest("button, select, input")) {
    windowApi.startDragging();
  }
});
$("#chat-close").addEventListener("click", () => {
  $("#chat-panel").classList.add("hidden");
  paintState();
});
$("#dock-identity-select").addEventListener("change", (event) => {
  switchActiveIdentity(event.target.value).catch((err) => showMessage(String(err), "error"));
});
$("#message-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const input = $("#message-input");
  const text = input.value;
  input.value = "";
  send(text);
});

async function beginRecording(event) {
  event.preventDefault();
  if (state.recording || !state.settings.masterEnabled || !state.settings.micEnabled) {
    if (!state.settings.masterEnabled || !state.settings.micEnabled) {
      showMessage("Enable Companion and Mic in Settings first.", "error");
    }
    return;
  }
  try {
    await invoke("stop_tts");
    await invoke("start_mic");
    state.recording = true;
    $("#talk-button").setAttribute("aria-pressed", "true");
    $("#talk-button").textContent = "Recording… release to send";
  } catch (error) { showMessage(String(error), "error"); }
}
async function endRecording() {
  if (!state.recording) return;
  state.recording = false;
  $("#talk-button").setAttribute("aria-pressed", "false");
  $("#talk-button").innerHTML = "<span>●</span> Hold to talk";
  try {
    const audioBase64 = await invoke("stop_mic");
    await send("", { audioBase64 });
  } catch (error) { showMessage(String(error), "error"); }
}
const talkButton = $("#talk-button");
talkButton.addEventListener("pointerdown", beginRecording);
talkButton.addEventListener("pointerup", endRecording);
talkButton.addEventListener("pointerleave", endRecording);
talkButton.addEventListener("pointercancel", endRecording);
window.addEventListener("blur", endRecording);

// Settings overlay controls
$("#settings-close").addEventListener("click", () => $("#settings-overlay").classList.add("hidden"));
$("#settings-overlay").addEventListener("click", (event) => {
  if (event.target === $("#settings-overlay")) $("#settings-overlay").classList.add("hidden");
});

// Privacy
$("#master-toggle").addEventListener("click", async () => {
  const enabled = !state.settings.masterEnabled;
  try {
    state.settings = await invoke("set_privacy", {
      masterEnabled: enabled,
      micEnabled: enabled && state.settings.micEnabled,
      cameraEnabled: enabled && state.settings.cameraEnabled,
      screenEnabled: enabled && state.settings.screenEnabled
    });
    paintState();
    updateScreenTimer();
  } catch (error) { showMessage(String(error), "error"); }
});

document.querySelectorAll(".privacy-toggle").forEach((button) => {
  button.addEventListener("click", async () => {
    const key = `${button.dataset.privacy}Enabled`;
    const next = { ...state.settings, [key]: !state.settings[key] };
    try {
      state.settings = await invoke("set_privacy", {
        masterEnabled: state.settings.masterEnabled,
        micEnabled: next.micEnabled,
        cameraEnabled: next.cameraEnabled,
        screenEnabled: next.screenEnabled
      });
      paintState();
      updateScreenTimer();
    } catch (error) { showMessage(String(error), "error"); }
  });
});

// API Profiles controls
$("#routing-mode-select").addEventListener("change", async (event) => {
  await persistCurrentSettings({ routingMode: event.target.value });
  setFeedback("#profile-feedback", `Routing mode updated.`);
});
$("#prof-provider").addEventListener("change", (event) => {
  if (!state.editingProfileId) applyProviderDefaults(event.target.value);
});
$("#prof-key-toggle").addEventListener("click", () => {
  const input = $("#prof-key");
  input.type = input.type === "password" ? "text" : "password";
  $("#prof-key-toggle").textContent = input.type === "password" ? "Show" : "Hide";
});
$("#prof-cancel-btn").addEventListener("click", resetProfileForm);
$("#fetch-models-btn").addEventListener("click", async () => {
  const provider = $("#prof-provider").value;
  const profile = {
    id: state.editingProfileId || "model-discovery",
    label: $("#prof-label").value.trim() || provider,
    provider,
    apiKey: $("#prof-key").value.trim(),
    baseUrl: $("#prof-base-url").value.trim() || PROVIDER_DEFAULTS[provider]?.baseUrl || "",
    model: $("#prof-model").value.trim() || PROVIDER_DEFAULTS[provider]?.model || "",
    supportsVision: $("#prof-vision").checked,
    thinkingLevel: $("#prof-thinking").value.trim() || null,
    enabled: true,
    priority: 1
  };
  setFeedback("#profile-feedback", "Fetching available models…");
  try {
    const models = await invoke("fetch_provider_models", { profile });
    const suggestions = $("#provider-model-options");
    suggestions.replaceChildren();
    for (const model of models) {
      const option = document.createElement("option");
      option.value = model;
      suggestions.append(option);
    }
    setFeedback("#profile-feedback", `Loaded ${models.length} model IDs; choose one from the Model field.`);
  } catch (error) {
    setFeedback("#profile-feedback", String(error), true);
  }
});
$("#prof-save-btn").addEventListener("click", async () => {
  const label = $("#prof-label").value.trim();
  const provider = $("#prof-provider").value;
  const apiKey = $("#prof-key").value.trim();
  const baseUrl = $("#prof-base-url").value.trim() || null;
  const model = $("#prof-model").value.trim();
  const thinkingLevel = $("#prof-thinking").value.trim() || null;
  const priority = Math.max(1, Number($("#prof-priority").value) || 1);
  const supportsVision = $("#prof-vision").checked;
  const enabled = $("#prof-enabled").checked;

  if (!label) return setFeedback("#profile-feedback", "Enter a label for this profile.", true);
  if (!model) return setFeedback("#profile-feedback", "Enter a model ID.", true);
  if (!apiKey && provider !== "openai_compatible") {
    return setFeedback("#profile-feedback", "Enter an API key for this provider.", true);
  }

  const profile = {
    id: state.editingProfileId || makeId(provider),
    label,
    provider,
    apiKey,
    baseUrl,
    model,
    supportsVision,
    thinkingLevel,
    enabled,
    priority
  };

  const list = [...(state.settings.apiProfiles || [])];
  const existingIdx = list.findIndex((p) => p.id === profile.id);
  if (existingIdx >= 0) list[existingIdx] = profile;
  else list.push(profile);

  try {
    await persistCurrentSettings({ apiProfiles: list });
    state.statuses = await invoke("get_llm_statuses");
    paintProfiles();
    paintIdentities();
    setFeedback("#profile-feedback", existingIdx >= 0 ? `Updated "${label}".` : `Added "${label}".`);
    resetProfileForm();
  } catch (err) {
    setFeedback("#profile-feedback", String(err), true);
  }
});

// Companion Identity controls
$("#identity-select").addEventListener("change", (event) => {
  switchActiveIdentity(event.target.value).catch((err) => setFeedback("#identity-feedback", String(err), true));
});
$("#memory-add-btn").addEventListener("click", async () => {
  const fact = $("#memory-fact-input").value.trim();
  if (!fact) return setFeedback("#memory-feedback", "Enter a fact to pin.", true);
  try {
    state.memoryFacts = await invoke("add_memory_fact", {
      identityId: state.settings.activeIdentityId,
      fact
    });
    $("#memory-fact-input").value = "";
    paintMemoryFacts();
    setFeedback("#memory-feedback", "Pinned locally for this companion.");
  } catch (error) {
    setFeedback("#memory-feedback", String(error), true);
  }
});
$("#memory-facts").addEventListener("click", async (event) => {
  const button = event.target.closest("button[data-memory-index]");
  if (!button) return;
  try {
    state.memoryFacts = await invoke("delete_memory_fact", {
      identityId: state.settings.activeIdentityId,
      index: Number(button.dataset.memoryIndex)
    });
    paintMemoryFacts();
  } catch (error) {
    setFeedback("#memory-feedback", String(error), true);
  }
});
$("#memory-clear-btn").addEventListener("click", async () => {
  if (!window.confirm("Clear all pinned facts and recent turns for this identity?")) return;
  try {
    await invoke("clear_memory", { identityId: state.settings.activeIdentityId });
    state.memoryFacts = [];
    paintMemoryFacts();
    setFeedback("#memory-feedback", "This identity's local memory was cleared.");
  } catch (error) {
    setFeedback("#memory-feedback", String(error), true);
  }
});
$("#identity-new-btn").addEventListener("click", () => {
  state.creatingIdentity = true;
  $("#id-name").value = "";
  $("#id-emotion").value = "neutral";
  $("#id-role").value = "";
  $("#id-style").value = "";
  $("#id-prompt").value = "";
  $("#id-linked-model").value = "";
  $("#id-preferred-profile").value = "";
  $("#id-name").focus();
  setFeedback("#identity-feedback", "Fill in details and click Save identity.");
});
$("#identity-save-btn").addEventListener("click", async () => {
  const name = $("#id-name").value.trim();
  if (!name) return setFeedback("#identity-feedback", "Enter a companion name.", true);

  const id = state.creatingIdentity ? makeId("identity") : state.settings.activeIdentityId;
  const entry = {
    id,
    name,
    role: $("#id-role").value.trim(),
    speakingStyle: $("#id-style").value.trim(),
    defaultEmotion: $("#id-emotion").value,
    systemPrompt: $("#id-prompt").value.trim(),
    linkedModel: $("#id-linked-model").value || null,
    preferredProfileId: $("#id-preferred-profile").value || null
  };

  const list = [...(state.settings.identities || [])];
  const idx = list.findIndex((i) => i.id === id);
  if (idx >= 0) list[idx] = entry;
  else list.push(entry);

  try {
    state.creatingIdentity = false;
    await persistCurrentSettings({ identities: list, activeIdentityId: id });
    paintIdentities();
    setFeedback("#identity-feedback", `Saved identity "${name}".`);
  } catch (err) {
    setFeedback("#identity-feedback", String(err), true);
  }
});
$("#identity-delete-btn").addEventListener("click", async () => {
  const list = state.settings.identities || [];
  if (list.length <= 1) {
    return setFeedback("#identity-feedback", "Keep at least one companion identity.", true);
  }
  const activeId = state.settings.activeIdentityId;
  const nextList = list.filter((i) => i.id !== activeId);
  try {
    state.creatingIdentity = false;
    await persistCurrentSettings({ identities: nextList, activeIdentityId: nextList[0].id });
    paintIdentities();
    setFeedback("#identity-feedback", "Deleted identity.");
  } catch (err) {
    setFeedback("#identity-feedback", String(err), true);
  }
});

// Model & layout controls
$("#model-select").addEventListener("change", async (event) => {
  state.activeModel = event.target.value;
  if (state.activeModel === "default" || state.activeModel.startsWith("2d:")) {
    state.settings.mode = "2d";
    $("#mode-select").value = "2d";
    await apply2DPack(state.activeModel);
  } else if (state.activeModel.startsWith("3d:")) {
    state.settings.mode = "3d";
    $("#mode-select").value = "3d";
  }
  updateMode();
});
$("#mode-select").addEventListener("change", (event) => {
  state.settings.mode = event.target.value;
  updateMode();
});
$("#fps-select").addEventListener("change", (event) => {
  state.settings.fpsCap = Number(event.target.value);
  avatar3d?.setQuality(state.settings.avatarQuality || "med", state.settings.fpsCap);
});
$("#quality-select")?.addEventListener("change", (event) => {
  state.settings.avatarQuality = event.target.value;
  avatar2d?.setQuality(state.settings.avatarQuality);
  avatar3d?.setQuality(state.settings.avatarQuality, Number(state.settings.fpsCap) || 30);
});

const EDGE_BLEND_KEY = "aethermate.edgeBlend";
const DEFAULT_EDGE_BLEND = {
  feather: 0,
  trim: 0,
  glowEnabled: false,
  glowColor: "#a7e1c4"
};

function loadEdgeBlend() {
  try {
    const raw = localStorage.getItem(EDGE_BLEND_KEY);
    if (!raw) return { ...DEFAULT_EDGE_BLEND };
    const parsed = JSON.parse(raw);
    return {
      feather: Math.max(0, Math.min(100, Number(parsed.feather) || 0)),
      trim: Math.max(0, Math.min(4, Number(parsed.trim) || 0)),
      glowEnabled: Boolean(parsed.glowEnabled),
      glowColor: /^#[0-9a-fA-F]{6}$/.test(parsed.glowColor) ? parsed.glowColor : "#a7e1c4"
    };
  } catch {
    return { ...DEFAULT_EDGE_BLEND };
  }
}

function saveEdgeBlend(blend) {
  try {
    localStorage.setItem(EDGE_BLEND_KEY, JSON.stringify(blend));
  } catch {
    // Ignore storage quota errors
  }
}

function syncEdgeBlendControls(blend) {
  if ($("#edge-feather-slider")) $("#edge-feather-slider").value = String(blend.feather);
  if ($("#edge-feather-value")) $("#edge-feather-value").textContent = `${blend.feather}%`;
  if ($("#edge-trim-slider")) $("#edge-trim-slider").value = String(blend.trim);
  if ($("#edge-trim-value")) $("#edge-trim-value").textContent = `${blend.trim} px`;
  if ($("#edge-glow-toggle")) $("#edge-glow-toggle").checked = blend.glowEnabled;
  if ($("#edge-glow-color")) $("#edge-glow-color").value = blend.glowColor;
}

function applyEdgeBlend(blend, immediate = false) {
  syncEdgeBlendControls(blend);
  avatar2d?.setEdgeBlend(blend, immediate);
}

const initialEdgeBlend = loadEdgeBlend();
applyEdgeBlend(initialEdgeBlend, true);

function updateEdgeBlendFromUi(immediate = false) {
  const next = {
    feather: Number($("#edge-feather-slider")?.value) || 0,
    trim: Number($("#edge-trim-slider")?.value) || 0,
    glowEnabled: Boolean($("#edge-glow-toggle")?.checked),
    glowColor: $("#edge-glow-color")?.value || "#a7e1c4"
  };
  saveEdgeBlend(next);
  applyEdgeBlend(next, immediate);
}

$("#edge-feather-slider")?.addEventListener("input", () => updateEdgeBlendFromUi(false));
$("#edge-trim-slider")?.addEventListener("input", () => updateEdgeBlendFromUi(false));
$("#edge-glow-toggle")?.addEventListener("change", () => updateEdgeBlendFromUi(true));
$("#edge-glow-color")?.addEventListener("input", () => updateEdgeBlendFromUi(true));
$("#edge-blend-reset")?.addEventListener("click", () => {
  saveEdgeBlend(DEFAULT_EDGE_BLEND);
  applyEdgeBlend(DEFAULT_EDGE_BLEND, true);
});
window.addEventListener("storage", (event) => {
  if (event.key === EDGE_BLEND_KEY) {
    applyEdgeBlend(loadEdgeBlend(), false);
  }
});
function renderOllamaStatus(st) {
  if (!st) return;
  const startBtn = $("#ollama-start-btn");
  const stopBtn = $("#ollama-stop-btn");
  if (st.running) {
    if (startBtn) startBtn.textContent = "Running ✓";
    if (startBtn) startBtn.disabled = true;
    if (stopBtn) stopBtn.disabled = !st.managed;
    const list = st.models?.length ? st.models.slice(0, 5).join(", ") : "no models pulled yet";
    const owner = st.managed ? "app-managed" : "external";
    setFeedback("#ollama-status-text", `Running (${owner}) · ${st.models?.length || 0} model(s): ${list}`);
  } else if (st.installed) {
    if (startBtn) {
      startBtn.textContent = "Start Ollama";
      startBtn.disabled = false;
    }
    if (stopBtn) stopBtn.disabled = true;
    setFeedback("#ollama-status-text", `Stopped · Found at ${st.path}`);
  } else {
    if (startBtn) {
      startBtn.textContent = "Start Ollama";
      startBtn.disabled = false;
    }
    if (stopBtn) stopBtn.disabled = true;
    setFeedback("#ollama-status-text", "Not found on PATH, C:, or D:. Set a custom path above.", "error");
  }
}

async function refreshOllamaStatus() {
  if (windowMode !== "settings") return;
  try {
    const customPath = $("#ollama-path-input")?.value.trim() || "";
    const st = await invoke("ollama_status", { customPath: customPath || null });
    renderOllamaStatus(st);
  } catch (err) {
    setFeedback("#ollama-status-text", String(err), "error");
  }
}

$("#ollama-start-btn")?.addEventListener("click", async () => {
  const btn = $("#ollama-start-btn");
  if (btn) {
    btn.disabled = true;
    btn.textContent = "Starting…";
  }
  setFeedback("#ollama-status-text", "Launching hidden ollama serve…");
  try {
    const customPath = $("#ollama-path-input")?.value.trim() || "";
    const st = await invoke("start_ollama_server", { customPath: customPath || null });
    renderOllamaStatus(st);
  } catch (err) {
    if (btn) {
      btn.disabled = false;
      btn.textContent = "Start Ollama";
    }
    setFeedback("#ollama-status-text", String(err), "error");
  }
});

$("#ollama-stop-btn")?.addEventListener("click", async () => {
  try {
    await invoke("stop_ollama_server");
    await refreshOllamaStatus();
  } catch (err) {
    setFeedback("#ollama-status-text", String(err), "error");
  }
});

$("#ollama-refresh-btn")?.addEventListener("click", () => {
  refreshOllamaStatus();
});

$("#interval-select").addEventListener("input", (event) => {
  $("#interval-value").textContent = `${event.target.value} sec`;
  state.settings.screenshotInterval = Number(event.target.value);
});
$("#scale-slider").addEventListener("input", (event) => {
  const pct = Number(event.target.value);
  $("#scale-value").textContent = `${pct}%`;
  state.settings.avatarScale = pct / 100;
  avatar2d?.setScale(state.settings.avatarScale);
});
async function refreshKokoroStatus() {
  if (windowMode !== "settings") return;
  try {
    const st = await invoke("kokoro_status");
    const btn = $("#kokoro-install-btn");
    if (st.installed) {
      if (btn) {
        btn.textContent = "Kokoro-82M Installed ✓";
        btn.disabled = true;
      }
      setFeedback("#kokoro-install-status", `Ready (${st.totalMb.toFixed(0)} MB)`);
    } else {
      if (btn) {
        btn.textContent = "Download Kokoro-82M (~337 MB)";
        btn.disabled = false;
      }
      setFeedback("#kokoro-install-status", "Not downloaded yet — click to install in one click.");
    }
  } catch (err) {
    setFeedback("#kokoro-install-status", String(err), true);
  }
}

$("#kokoro-install-btn")?.addEventListener("click", async () => {
  const btn = $("#kokoro-install-btn");
  if (btn) {
    btn.disabled = true;
    btn.textContent = "Downloading…";
  }
  setFeedback("#kokoro-install-status", "Starting Kokoro-82M download…");
  try {
    await invoke("install_kokoro_models");
    await refreshKokoroStatus();
  } catch (err) {
    if (btn) {
      btn.disabled = false;
      btn.textContent = "Retry Kokoro-82M Download";
    }
    setFeedback("#kokoro-install-status", String(err), true);
  }
});

listen("kokoro-install-progress", ({ payload }) => {
  if (!payload) return;
  setFeedback("#kokoro-install-status", payload.message);
  const btn = $("#kokoro-install-btn");
  if (btn && payload.pct < 100) btn.textContent = `Downloading… ${payload.pct}%`;
});

$("#tts-refresh-btn").addEventListener("click", () => {
  loadTtsOptions().then(() => setFeedback("#tts-feedback", "Audio devices & voices refreshed."));
});
$("#tts-test-btn").addEventListener("click", async () => {
  const voice = $("#tts-voice-select").value || "en-US-AriaNeural";
  const outputDevice = $("#tts-output-select").value || "default";
  setFeedback("#tts-feedback", "Playing test voice…");
  try {
    await invoke("test_tts", {
      voice,
      outputDevice,
      engine: $("#tts-engine-select").value || "edge",
      rate: Number($("#tts-rate-slider").value),
      pitch: Number($("#tts-pitch-slider").value),
      piperExecutable: $("#piper-executable").value.trim(),
      piperModel: $("#piper-model").value.trim(),
      ttsMode: $("#tts-mode-select")?.value || "auto",
      kokoroVoice: $("#kokoro-voice-select")?.value || "af_heart",
      gamingMode: Boolean($("#gaming-mode-check")?.checked)
    });
    setFeedback("#tts-feedback", "Testing voice…");
  } catch (err) {
    setFeedback("#tts-feedback", String(err), true);
  }
});
$("#tts-enabled-check").addEventListener("change", (event) => {
  state.settings.ttsEnabled = event.target.checked;
});
$("#tts-voice-select").addEventListener("change", (event) => {
  state.settings.ttsVoice = event.target.value;
});
$("#tts-output-select").addEventListener("change", (event) => {
  state.settings.ttsOutputDevice = event.target.value;
});
$("#lock-layout-check").addEventListener("change", (event) => {
  state.settings.layoutLocked = event.target.checked;
  paintState();
});
$("#click-through-check").addEventListener("change", async (event) => {
  const enabled = event.target.checked;
  try {
    await invoke("set_click_through", { enabled });
    state.settings.clickThrough = enabled;
    paintState();
  } catch (error) {
    event.target.checked = !enabled;
    setFeedback("#settings-feedback", String(error), true);
  }
});

// Upload 2D Model (4 required + 6 optional expressions + legacy angry)
$("#upload-2d-btn").addEventListener("click", async () => {
  const name = $("#upload-2d-name").value.trim();
  const idle = $("#file-idle").files?.[0];
  const blink = $("#file-blink").files?.[0];
  const talk = $("#file-talk").files?.[0];
  const blinkTalk = $("#file-blink-talk").files?.[0];
  const excited = $("#file-excited")?.files?.[0];
  const blush = $("#file-blush")?.files?.[0];
  const surprised = $("#file-surprised")?.files?.[0];
  const wink = $("#file-wink")?.files?.[0];
  const pout = $("#file-pout")?.files?.[0];
  const sleepy = $("#file-sleepy")?.files?.[0];
  const angry = $("#file-angry")?.files?.[0];

  if (!name) return setFeedback("#upload-2d-feedback", "Please enter a model name.", true);
  if (!idle || !blink || !talk || !blinkTalk) {
    return setFeedback("#upload-2d-feedback", "Select 1. Idle, 2. Talking, 3. Blinking, and 4. Blinking Talking PNGs.", true);
  }
  setFeedback("#upload-2d-feedback", "Uploading…");
  try {
    const entry = await invoke("upload_2d_model", {
      input: {
        name,
        idleBase64: await readFileAsBase64(idle),
        blinkBase64: await readFileAsBase64(blink),
        talkBase64: await readFileAsBase64(talk),
        blinkTalkBase64: await readFileAsBase64(blinkTalk),
        excitedBase64: excited ? await readFileAsBase64(excited) : null,
        blushBase64: blush ? await readFileAsBase64(blush) : null,
        surprisedBase64: surprised ? await readFileAsBase64(surprised) : null,
        winkBase64: wink ? await readFileAsBase64(wink) : null,
        poutBase64: pout ? await readFileAsBase64(pout) : null,
        sleepyBase64: sleepy ? await readFileAsBase64(sleepy) : null,
        angryBase64: angry ? await readFileAsBase64(angry) : null
      }
    });
    state.settings.selectedModel = entry.id;
    state.settings.mode = "2d";
    $("#mode-select").value = "2d";
    await persistCurrentSettings({ selectedModel: entry.id, mode: "2d" });
    await refreshModels(entry.id);
    setFeedback("#upload-2d-feedback", `Uploaded & selected "${entry.name}".`);
    $("#upload-2d-name").value = "";
  } catch (error) {
    setFeedback("#upload-2d-feedback", String(error), true);
  }
});

// Upload 3D VRM Model
$("#upload-3d-btn").addEventListener("click", async () => {
  const file = $("#file-vrm").files?.[0];
  if (!file) return setFeedback("#upload-3d-feedback", "Select a .vrm file first.", true);
  const rawName = $("#upload-3d-name").value.trim() || file.name.replace(/\.vrm$/i, "");
  setFeedback("#upload-3d-feedback", "Uploading…");
  try {
    const entry = await invoke("upload_vrm_model", {
      name: rawName,
      vrmBase64: await readFileAsBase64(file)
    });
    state.settings.selectedModel = entry.id;
    state.settings.mode = "3d";
    $("#mode-select").value = "3d";
    await persistCurrentSettings({ selectedModel: entry.id, mode: "3d" });
    await refreshModels(entry.id);
    setFeedback("#upload-3d-feedback", `Uploaded & selected "${entry.name}".`);
    $("#upload-3d-name").value = "";
    $("#file-vrm").value = "";
  } catch (error) {
    setFeedback("#upload-3d-feedback", String(error), true);
  }
});

$("#settings-save").addEventListener("click", () => {
  persistCurrentSettings({
    selectedModel: state.activeModel,
    mode: $("#mode-select").value,
    fpsCap: Number($("#fps-select").value),
    avatarQuality: $("#quality-select")?.value || state.settings.avatarQuality || "med",
    ollamaAutostart: $("#ollama-autostart-check") ? $("#ollama-autostart-check").checked : Boolean(state.settings.ollamaAutostart),
    ollamaPath: $("#ollama-path-input") ? $("#ollama-path-input").value.trim() : (state.settings.ollamaPath || ""),
    smartEcoMode: $("#smart-eco-check") ? $("#smart-eco-check").checked : (state.settings.smartEcoMode !== false),
    activeAppReactions: $("#app-reactions-check") ? $("#app-reactions-check").checked : (state.settings.activeAppReactions !== false),
    darkGlowMode: $("#dark-glow-check") ? $("#dark-glow-check").checked : Boolean(state.settings.darkGlowMode),
    musicReactive: $("#music-reactive-check") ? $("#music-reactive-check").checked : Boolean(state.settings.musicReactive),
    taskbarSitEnabled: $("#taskbar-sit-check") ? $("#taskbar-sit-check").checked : Boolean(state.settings.taskbarSitEnabled),
    pomodoroEnabled: $("#pomodoro-check") ? $("#pomodoro-check").checked : Boolean(state.settings.pomodoroEnabled),
    pomodoroMinutes: $("#pomodoro-slider") ? Number($("#pomodoro-slider").value) : (Number(state.settings.pomodoroMinutes) || 45),
    screenshotInterval: Number($("#interval-select").value),
    layoutLocked: $("#lock-layout-check").checked,
    avatarScale: Number($("#scale-slider").value) / 100,
    ttsEnabled: $("#tts-enabled-check").checked,
    hoverVoiceEnabled: $("#hover-voice-check") ? $("#hover-voice-check").checked : (state.settings.hoverVoiceEnabled !== false),
    idleVoiceVolume: $("#idle-volume-slider") ? Number($("#idle-volume-slider").value) : Number(state.settings.idleVoiceVolume ?? 65),
    sfxEnabled: $("#sfx-enabled-check") ? $("#sfx-enabled-check").checked : (state.settings.sfxEnabled !== false),
    sfxVolume: $("#sfx-volume-slider") ? Number($("#sfx-volume-slider").value) : Number(state.settings.sfxVolume ?? 55),
    idleLinesEnabled: $("#idle-lines-check") ? $("#idle-lines-check").checked : (state.settings.idleLinesEnabled !== false),
    idleLinesIntervalSec: $("#idle-interval-slider") ? Number($("#idle-interval-slider").value) : (Number(state.settings.idleLinesIntervalSec) || 30),
    idleLineCategories: (() => {
      const checked = Array.from(document.querySelectorAll(".idle-cat-check"))
        .filter((box) => box.checked)
        .map((box) => box.value);
      return checked.length ? checked : DEFAULT_IDLE_CATEGORIES;
    })(),
    ttsVoice: $("#tts-voice-select").value || "en-US-AriaNeural",
    ttsOutputDevice: $("#tts-output-select").value || "default",
    ttsEngine: $("#tts-engine-select").value || "edge",
    ttsMode: $("#tts-mode-select")?.value || state.settings.ttsMode || "auto",
    kokoroVoice: $("#kokoro-voice-select")?.value || state.settings.kokoroVoice || "af_heart",
    edgeVoice: $("#tts-voice-select")?.value || state.settings.edgeVoice || "en-US-AriaNeural",
    gamingMode: $("#gaming-mode-check") ? $("#gaming-mode-check").checked : Boolean(state.settings.gamingMode),
    ttsVibe: $("#deep-sultry-check")?.checked
      ? "sultry"
      : $("#tts-vibe-select")?.value || state.settings.ttsVibe || "default",
    ttsRate: Number($("#tts-rate-slider").value),
    ttsPitch: Number($("#tts-pitch-slider").value),
    ttsPiperExecutable: $("#piper-executable").value.trim(),
    ttsPiperModel: $("#piper-model").value.trim(),
    lipSyncSensitivity: Number($("#lip-sensitivity-slider").value),
    mouthDelayMs: Number($("#mouth-delay-slider").value),
    proactivePing: $("#proactive-ping-check").checked,
    proactiveIntervalMinutes: Number($("#proactive-interval-slider").value),
    compactDock: Boolean(state.settings.compactDock),
    micDeviceId: $("#mic-device-select").value || "default",
    pushToTalkKey: $("#ptt-key-select").value || "ControlRight",
    chatOpacity: Number($("#chat-opacity-slider").value),
    avatarOpacity: Number($("#avatar-opacity-slider").value),
    glassOpacity: Number($("#glass-opacity-slider").value),
    glassBlur: Number($("#glass-blur-slider").value),
    continuousListening: $("#continuous-listening-check").checked,
    micSensitivity: Number($("#mic-sensitivity-slider").value),
    silenceTimeoutMs: Number($("#silence-timeout-slider").value)
  })
    .then(async () => {
      setFeedback("#settings-feedback", "Saved on this PC.");
      await refreshModels(state.activeModel);
      updateScreenTimer();
    })
    .catch((error) => setFeedback("#settings-feedback", String(error), true));
});

$("#continuous-listening-check").addEventListener("change", async (event) => {
  try {
    state.settings = await invoke("set_continuous_listening", {
      enabled: event.currentTarget.checked
    });
    paintState();
  } catch (error) {
    event.currentTarget.checked = Boolean(state.settings?.continuousListening);
    setFeedback("#mic-feedback", String(error), true);
  }
});
$("#mic-sensitivity-slider").addEventListener("input", (event) => {
  $("#mic-sensitivity-value").textContent = event.currentTarget.value;
});
$("#silence-timeout-slider").addEventListener("input", (event) => {
  $("#silence-timeout-value").textContent = `${event.currentTarget.value} ms`;
});
$("#tts-rate-slider").addEventListener("input", (event) => {
  $("#tts-rate-value").textContent = `${event.currentTarget.value}%`;
});
$("#tts-pitch-slider").addEventListener("input", (event) => {
  $("#tts-pitch-value").textContent = event.currentTarget.value;
});
$("#lip-sensitivity-slider").addEventListener("input", (event) => {
  $("#lip-sensitivity-value").textContent = `${event.currentTarget.value}%`;
});
$("#mouth-delay-slider").addEventListener("input", (event) => {
  $("#mouth-delay-value").textContent = `${event.currentTarget.value} ms`;
});
$("#proactive-interval-slider").addEventListener("input", (event) => {
  $("#proactive-interval-value").textContent = `${event.currentTarget.value} min`;
});
$("#pomodoro-slider")?.addEventListener("input", (event) => {
  $("#pomodoro-value").textContent = `${event.currentTarget.value} min`;
});
$("#dark-glow-check")?.addEventListener("change", (event) => {
  avatar3d?.setDarkGlow(event.currentTarget.checked);
});
listen("foreground-app", ({ payload }) => {
  if (windowMode !== "main" || !payload || !state.settings) return;
  const smartEco = state.settings.smartEcoMode !== false;
  state.isFullscreenEco = smartEco && Boolean(payload.isFullscreenGame);
  if (smartEco && state.settings.ttsMode === "auto") {
    invoke("set_gaming_mode", { enabled: Boolean(payload.isFullscreenGame) }).catch(() => {});
  }
  avatar2d?.setEcoPaused(state.isFullscreenEco);
  avatar3d?.setEcoPaused(state.isFullscreenEco);
  if (state.isFullscreenEco) {
    avatar2d?.setMusicEnergy(0);
    avatar3d?.setSitting(false);
    avatar3d?.setMusicEnergy(0);
  }
  if (!state.settings.activeAppReactions || !state.settings.masterEnabled || state.ttsPlaying) return;
  const cat = payload.category;
  const now = Date.now();
  if (now - (state.lastAppCueAt[cat] || 0) < 90_000) return;
  const cueMap = {
    valorant: { text: "Lock in! Good luck~ 🎯", emotion: "excited", fx: "sparkle" },
    coding: { text: "Focus mode: coding! ✨", emotion: "encouraging", fx: "sparkle" },
    music: { text: "Vibing to music~ ♪", emotion: "happy", fx: "music" }
  };
  const cue = cueMap[cat];
  if (!cue) return;
  state.lastAppCueAt[cat] = now;
  showWhisperCue(cue.text, 3800);
  if (!state.isFullscreenEco) particles?.burst(cue.fx, 3);
  if (cat === "music" && state.settings.musicReactive && !state.isFullscreenEco) {
    avatar2d?.setMusicEnergy(0.75);
    avatar3d?.setMusicEnergy(0.75);
  } else {
    avatar2d?.setMusicEnergy(0);
    avatar3d?.setMusicEnergy(0);
  }
  avatar2d?.setEmotion({ emotion: cue.emotion, gesture: "idle", intensity: 0.6 });
  avatar3d?.setEmotion({ emotion: cue.emotion, gesture: "idle", intensity: 0.6 });
  setTimeout(() => {
    avatar2d?.setEmotion(state.lastEmotion);
    avatar3d?.setEmotion(state.lastEmotion);
  }, 2400);
});

$("#deep-sultry-check")?.addEventListener("change", (event) => {
  if (event.currentTarget.checked && $("#tts-vibe-select")) {
    $("#tts-vibe-select").value = "sultry";
  } else if ($("#tts-vibe-select")?.value === "sultry") {
    $("#tts-vibe-select").value = "flirty";
  }
});
$("#tts-vibe-select")?.addEventListener("change", (event) => {
  if ($("#deep-sultry-check")) {
    $("#deep-sultry-check").checked = event.currentTarget.value === "sultry";
  }
});
$("#idle-interval-slider")?.addEventListener("input", (event) => {
  $("#idle-interval-value").textContent = `${event.currentTarget.value} sec`;
});
$("#idle-volume-slider")?.addEventListener("input", (event) => {
  $("#idle-volume-value").textContent = `${event.currentTarget.value}%`;
});
$("#sfx-volume-slider")?.addEventListener("input", (event) => {
  const val = Number(event.currentTarget.value);
  $("#sfx-volume-value").textContent = `${val}%`;
  sfx.configure({ enabled: $("#sfx-enabled-check")?.checked !== false, volumePercent: val });
});
$("#sfx-enabled-check")?.addEventListener("change", (event) => {
  sfx.configure({ enabled: event.currentTarget.checked, volumePercent: Number($("#sfx-volume-slider")?.value ?? 55) });
});
window.addEventListener("keydown", () => {
  state.lastTypingAt = Date.now();
}, true);

for (const [sliderId, labelId, suffix] of [
  ["chat-opacity-slider", "chat-opacity-value", "%"],
  ["avatar-opacity-slider", "avatar-opacity-value", "%"],
  ["glass-opacity-slider", "glass-opacity-value", "%"],
  ["glass-blur-slider", "glass-blur-value", "px"]
]) {
  $(`#${sliderId}`).addEventListener("input", () => {
    const value = Number($(`#${sliderId}`).value);
    $(`#${labelId}`).textContent = `${value}${suffix}`;
    const variable = {
      "chat-opacity-slider": "--chat-opacity",
      "avatar-opacity-slider": "--avatar-opacity",
      "glass-opacity-slider": "--glass-opacity",
      "glass-blur-slider": "--glass-blur"
    }[sliderId];
    document.documentElement.style.setProperty(
      variable,
      suffix === "px" ? `${value}px` : String(value / 100)
    );
  });
}

// Backend event listeners
listen("companion-response", ({ payload }) => {
  state.lastEmotion = payload;
  avatar2d?.setEmotion(payload);
  avatar3d?.setEmotion(payload);
  if (windowMode === "main" && payload?.emotion) {
    sfx.playEmotionCue(payload.emotion);
  }
  if (payload?.reply && windowMode !== "settings") {
    showMessage(payload.reply, "reply");
  }
});
listen("mic-started", () => {
  state.recording = true;
  if (windowMode === "main") sfx.playPttStart();
  if ($("#talk-button")) {
    $("#talk-button").setAttribute("aria-pressed", "true");
    $("#talk-button").textContent = state.settings?.continuousListening
      ? "Listening hands-free…"
      : "Listening (push-to-talk)… release to send";
  }
  if (windowMode === "main") {
    showToast(state.settings?.continuousListening
      ? "Continuous Listening is active"
      : "Listening… release push-to-talk to send", 6000);
  }
});
listen("settings-updated", async ({ payload }) => {
  if (!payload) return;
  const prevModel = state.activeModel;
  state.settings = payload;
  state.activeModel = payload.selectedModel || state.activeModel;
  paintState();
  if (windowMode === "settings") {
    paintProfiles();
    paintIdentities();
    await loadMemoryFacts().catch((error) => setFeedback("#memory-feedback", String(error), true));
  }
  if (windowMode === "chat") {
    paintIdentities();
  }
  if (windowMode === "main" && prevModel !== state.activeModel) {
    await apply2DPack(state.activeModel).catch(() => {});
    updateMode();
  }
});
listen("llm-telemetry", ({ payload }) => {
  state.statuses = payload.statuses || [];
  updateProviderBadge(payload);
  showWhisperCue(payload.fallbackUsed ? `🔁 via ${payload.label}` : `✨ via ${payload.label}`, 3000);
  if (windowMode === "settings" || !$("#settings-overlay").classList.contains("hidden")) {
    paintProfiles();
  }
});
listen("tts-amplitude", ({ payload }) => {
  const sensitivity = (Number(state.settings?.lipSyncSensitivity) || 100) / 100;
  const amplitude = Math.max(0, Math.min(1, (Number(payload) || 0) * sensitivity));
  const delay = Number(state.settings?.mouthDelayMs) || 0;
  const apply = () => {
    avatar2d?.setAmplitude(amplitude);
    avatar3d?.setAmplitude(amplitude);
  };
  if (delay > 0) setTimeout(apply, delay);
  else apply();
});
listen("tts-engine-used", ({ payload }) => {
  if (!payload) return;
  const label = payload.fallbackReason
    ? `Spoke via ${payload.engine} (${payload.voice}) — fallback`
    : `Spoke via ${payload.engine} (${payload.voice})`;
  setFeedback("#tts-feedback", label, Boolean(payload.fallbackReason));
});
listen("tts-fallback", ({ payload }) => {
  const message = String(payload);
  setFeedback("#tts-feedback", message, true);
  if (windowMode === "main") {
    showWhisperCue("⏳ SAPI fallback");
    if (!state.ttsFallbackNotified) {
      state.ttsFallbackNotified = true;
      showToast(message, 5500);
    }
  }
});
listen("mic-vad", ({ payload }) => {
  if (state.recording) $("#talk-button").textContent = payload ? "Listening…" : "Recording…";
  if (windowMode !== "main" || !state.settings?.continuousListening || !state.recording) return;
  clearTimeout(state.continuousTimer);
  if (!payload) {
    state.continuousTimer = setTimeout(finishContinuousUtterance,
      Number(state.settings.silenceTimeoutMs) || 900);
  }
});
listen("mic-stopped", () => {
  state.recording = false;
  if (windowMode === "main") sfx.playPttStop();
  $("#talk-button").setAttribute("aria-pressed", "false");
  $("#talk-button").innerHTML = "<span>●</span> Hold to talk";
});
listen("mic-error", ({ payload }) => {
  const message = String(payload);
  setFeedback("#mic-feedback", message, true);
  showMessage(message, "error");
});
listen("tts-started", () => {
  state.ttsPlaying = true;
  resetIdleLineTimer();
  if (windowMode === "main" && state.settings?.continuousListening && state.recording) {
    invoke("discard_mic").catch((error) => showMessage(String(error), "error"));
  }
});
listen("tts-stopped", () => {
  state.ttsPlaying = false;
  state.lastSpeechEndedAt = Date.now();
  resetIdleLineTimer();
  if (windowMode === "main" && state.settings?.continuousListening
      && state.settings.masterEnabled && state.settings.micEnabled && !state.recording) {
    invoke("start_mic").catch((error) => showMessage(String(error), "error"));
  }
});
listen("mic-diagnostic", ({ payload }) => {
  const message = String(payload);
  setFeedback("#mic-feedback", message);
  if (windowMode !== "settings") showToast(message, 4500);
});
listen("app-error", ({ payload }) => {
  if (windowMode === "main") sfx.playError();
  showMessage(String(payload), "error");
});
listen("screen-capture-request", () =>
  captureObserver("React briefly to this game screenshot with an encouraging, non-distracting callout.")
);
listen("click-through-changed", ({ payload }) => {
  state.settings.clickThrough = Boolean(payload);
  clearTimeout(state.longHoverTimer);
  state.longHoverTimer = null;
  avatar2d?.setCursorDisabled(state.settings.clickThrough);
  if (state.settings.clickThrough) {
    $("#blush-layer")?.classList.remove("active");
  }
  resetIdleLineTimer();
  paintState();
});
listen("menu-action", ({ payload }) => {
  if (windowMode !== "main" || !payload?.action) return;
  const { action } = payload;
  if (action === "toggle-move") {
    if (state.settings?.layoutLocked) return;
    state.moveMode = !state.moveMode;
    if (state.moveMode) state.resizeMode = false;
    paintState();
    if (state.moveMode) showToast("Drag anywhere to move · Esc when done");
  } else if (action === "toggle-resize") {
    if (state.settings?.layoutLocked) return;
    state.resizeMode = !state.resizeMode;
    if (state.resizeMode) state.moveMode = false;
    paintState();
    if (state.resizeMode) showToast("Drag corners to resize or scroll to scale");
  } else if (action === "toggle-flip") {
    avatar2d?.setFlipX(!avatar2d.flipX);
    paintState();
    showToast(avatar2d?.flipX ? "Flipped horizontally" : "Normal orientation");
  } else if (action === "toggle-chibi") {
    if (avatar2d) avatar2d.toggleChibi();
    if (avatar3d) avatar3d.toggleChibi();
    paintState();
  } else if (action === "close-app") {
    windowApi.close();
  }
});
if (windowMode === "menu") {
  let openedAt = Date.now();
  listen("menu-opened", async () => {
    openedAt = Date.now();
    state.settings = await invoke("get_settings").catch(() => state.settings);
    paintState();
  });
  window.addEventListener("blur", () => {
    if (Date.now() - openedAt < 250) return;
    invoke("close_context_menu").catch(() => {});
  });
  window.addEventListener("keydown", (event) => {
    if (event.key === "Escape") invoke("close_context_menu").catch(() => {});
  });
}
window.addEventListener("pointerdown", () => {
  state.lastInteractionAt = Date.now();
}, true);
window.addEventListener("keydown", () => {
  state.lastInteractionAt = Date.now();
}, true);

async function boot() {
  if (windowMode === "chat") {
    $("#chat-panel").classList.remove("hidden");
  } else if (windowMode === "settings") {
    $("#settings-overlay").classList.remove("hidden");
  } else if (windowMode === "menu") {
    $("#context-menu").classList.remove("hidden");
  }
  try {
    state.settings = await invoke("get_settings");
    if (windowMode === "menu") {
      paintState();
      return;
    }
    state.statuses = await invoke("get_llm_statuses").catch(() => []);
    $("#mode-select").value = state.settings.mode || "2d";
    $("#fps-select").value = String(state.settings.fpsCap || 30);
    $("#interval-select").value = String(state.settings.screenshotInterval || 15);
    $("#interval-value").textContent = `${state.settings.screenshotInterval || 15} sec`;
    resetProfileForm();
    paintState();
    paintProfiles();
    await refreshModels();
    if (windowMode === "main") {
      updateScreenTimer();
      // Pre-warm a small batch of common short lines in the background for instant 0 ms playback
      setTimeout(() => {
        if (!state.settings?.ttsEnabled) return;
        invoke("prewarm_tts", {
          lines: [
            ["Hey! Ready to hang out?", "happy"],
            ["You've got this!", "encouraging"],
            ["Clutch time energy!", "excited"],
            ["Posture check!", "calm"],
            ["Don't stare too long, I might blush.", "blush"]
          ]
        }).catch(() => {});
      }, 1500);
    } else if (windowMode === "chat") {
      $("#message-input")?.focus();
    } else if (windowMode === "settings") {
      await Promise.all([loadTtsOptions(), loadMicOptions(), loadMemoryFacts(), refreshKokoroStatus(), refreshOllamaStatus()]);
    }
  } catch (error) {
    showMessage(String(error), "error");
    if (windowMode === "main" && avatar2d) {
      await avatar2d.setPack(DEFAULT_AVATAR_PACK);
      avatar2d.start();
    }
  }
}
boot();
