# AetherMate

A lightweight Windows 11 desktop AI companion built with Tauri 2, Rust, and a vanilla JavaScript UI. Designed for low CPU/GPU overhead (great alongside fullscreen games like Valorant) with transparent desktop rendering, offline idle personality, multi-provider LLM fallback, and dual-engine neural TTS.

## What's New in v0.4.0

- **Tolerant LLM JSON Parser for Small Local Models (1B–2B Ollama):** `CompanionResponse` now defaults missing `emotion` (`"neutral"`), `gesture` (`"idle"`), and `intensity` (`0.4`), ignores extra unknown fields, strips `<think>...</think>` blocks, and gracefully falls back to plain-text replies when small local models omit or malform JSON.
- **Local Ollama / `localhost` Tuning:** OpenAI-compatible profiles pointing to `127.0.0.1` / `localhost` now use a **120-second** HTTP request timeout and pass `"think": false` when `thinking_level` is empty or `"none"`.

## What's New in v0.3.0

- **Separate Right-Click Menu Window:** Right-clicking the avatar now opens a dedicated fixed-size transparent menu popup (`224×416`) so resizing the avatar tiny never shrinks or clips the menu.
- **Click-Through (`F9`) Keeps Alive Without Cursor Tracking:** When click-through is enabled, the cursor is treated as disabled (zero hover/headpat/tracking reactions), while breathing, gentle autonomous wobbling/swaying, blinking, expressions, emojis/particles, and offline idle voice lines continue normally.
- **Seamless In-Place Upgrades:** Installing a newer `AetherMate_*_x64-setup.exe` over an older version upgrades in place and preserves all API keys, companion identities, settings (`config.json`), memory (`memory.json`), custom 2D/3D models, Kokoro weights (`%APPDATA%\com.aethermate.desktop\`), and Edge Blend settings (`localStorage`).

## What's New in v0.2.0

- **Dual-Engine Female TTS + Gaming Mode Switching:** Automatically routes speech to local **Kokoro-82M ONNX** (`af_heart`, `af_bella`, `af_sarah`, `bf_emma`) during normal desktop use and switches to **Edge Neural TTS** (`en-US-AriaNeural`, `en-US-AvaMultilingualNeural`, `en-US-JennyNeural`) when Gaming Mode is enabled or a fullscreen game is detected (keeping Windows SAPI strictly as a last-resort fallback).
- **One-Click Kokoro-82M Model Installer:** Download `kokoro-v1.0.onnx` and `voices-v1.0.bin` directly from **Settings → Voice & Audio Output (TTS)** with live progress — keeps the installer small and free of bundled weights.
- **Emotion & Sentence-Aware Prosody + Text Sanitizer:** Dynamically slows down for `sleepy`, `calm`, `sad`, `blush`, `flirty`, `thinking`, ellipses (`...`/`…`), and `~` drawls, and speeds up for `excited`, `surprised`, `happy`, exclamations (`!`/`!!`), and hype words. Strips emojis, kaomoji, underscores, hyphens, tildes, and stray commas so TTS never speaks punctuation names aloud.
- **Extended 10-Expression Default 2D Avatar:** Bundled transparent 10-sprite pack (`idle`, `talk`, `blink`, `blink_talk`, `excited`, `blush`, `surprised`, `wink`, `pout`, `sleepy`) with matching offline idle, hover, multi-click combo, and boop voice lines.
- **10-Slot 2D Model Uploader:** Upload custom PNGTuber packs directly from Settings (4 required core sprites + 6 optional expression sprites + legacy `angry`).
- **Cached Edge Blend / Halo Trim Controls:** Zero per-frame-CPU **Edge Feather / Blend** (`0–100%`), **Halo / Fringe Trim** (`0–4 px`), and optional **Edge Tint / Ambient Glow** for softening PNG cutout edges and removing white/dark fringes.

## Requirements

- Windows 11, WebView2 Runtime, and the Visual Studio 2022 C++ build tools (MSVC).
- Rust stable with the MSVC target.
- Node.js 20 or newer and npm.
- Tauri CLI 2 (included as a local npm dependency; no Cargo CLI install required).
- An API key for at least one AI provider (Google Gemini, Groq, OpenRouter, or any OpenAI-compatible endpoint).

## Run in development

From the project root in PowerShell:

```powershell
npm install
npx tauri dev
```

The first Rust and npm builds need internet access to download dependencies. The Vite dev server is started by Tauri on `127.0.0.1:1420`.

## Build a Windows installer

```powershell
npm install
npx tauri build
```

The generated NSIS installer is written under `src-tauri\target\release\bundle\nsis\`.

## First use and privacy

Open Settings from the avatar right-click menu or system tray, add one or more API key profiles (Gemini, Groq, OpenRouter, or OpenAI-compatible), choose an avatar/mode, then select **Save settings**. Keys are stored locally in `%APPDATA%\com.aethermate.desktop\config.json` and are **never** included in the installer or repository.

The master switch, Mic, Camera, Observer, and click-through all start off on every launch. Enable only the devices you intend to use:

- Choose an input device in Settings. Push-to-talk defaults to **Right Ctrl** and can be rebound to Right Alt, Caps Lock, V, or F12. The mic stream opens while recording and closes when recording ends or Mic/Companion is turned off.
- **Continuous Listening** is OFF by default. When enabled with Companion and Mic on, lightweight RMS VAD sends a voice segment after the configured silence timeout. It pauses microphone capture during TTS playback.
- The camera is opened for one still frame per interaction only when Camera is enabled; it is closed immediately after that frame is read.
- Observer captures a single downscaled display image on **F8**. While enabled it also captures at the configured 10–20 second interval and requests a brief response. This is not a continuous screen recording.
- Closing the avatar window hides it to the system tray; use **Tray → Quit AetherMate** to exit completely and stop the hidden background TTS worker.

### TTS Engines & Local Cache

AetherMate runs a hidden, `BelowNormal`-priority background TTS worker process with parallel sentence prefetching and a local disk cache (`cache/tts/`) keyed by `(engine, voice, emotion, rate, pitch, text)`:

- **Auto (default):** Uses local **Kokoro-82M ONNX** normally, and switches to **Edge Neural TTS** during Gaming Mode / fullscreen games.
- **Kokoro-82M Only:** Fully offline local neural TTS (download models in one click from Settings).
- **Edge Neural Only:** Low-CPU cloud TTS via Microsoft's Edge speech service (requires internet).
- **Custom Piper / Windows SAPI:** Offline fallback engines.

## Custom avatar models

In development the app creates `models\2d\` and `models\3d\` under the project root. In an installed build the folders are created under `%APPDATA%\com.aethermate.desktop\models\`, which is writable for the current user.

### 2D PNG pack

Upload directly from Settings (**Upload 2D Model**) or create `models\2d\<pack-name>\config.json` with transparent PNGs:

```json
{
  "name": "My Avatar",
  "idle": "idle.png",
  "talk": "talk.png",
  "blink": "blink.png",
  "blinkTalk": "blink_talk.png",
  "excited": "excited.png",
  "blush": "blush.png",
  "surprised": "surprised.png",
  "wink": "wink.png",
  "pout": "pout.png",
  "sleepy": "sleepy.png"
}
```

Only the first 4 sprites (`idle`, `talk`, `blink`, `blinkTalk`) are required; the 6 extended expressions automatically unlock richer idle, hover, click-combo, and boop reactions. Use **Edge Blending** in Settings to trim white/dark cutout halos and feather edges smoothly with zero per-frame CPU cost.

### 3D VRM

Drop a `.vrm` file into `models\3d\` (or upload via Settings) and choose **3D Desktop**. Three.js and `@pixiv/three-vrm` are bundled with the frontend; the renderer relaxes the T-pose automatically, supports cursor tracking, interactive headpats/arm-dragging/torso nudges, and respects your FPS cap (`60` / `30` / `15 FPS Eco`).

## Keyboard and controls

- **F8**: capture one screenshot and ask for a brief game reaction, if Observer and the master switch are enabled.
- **F9**: toggle click-through without needing to click the overlay.
- **Push-to-talk**: **Right Ctrl** by default (configurable in Settings), works even when the Chat window is closed.
- **Right-click menu**: open Chat/Settings, toggle Companion, Continuous Listening, Compact gaming mode, Move, Resize, Flip horizontal, Chibi mode, Lock layout, Click-through, or hide to tray.
- **System tray**: Show/Hide Companion, Open Chat, Open Settings, or Quit AetherMate.

## Implementation notes

- Multi-provider LLM router supports `gemini`, `groq`, `openrouter`, and `openai_compatible` profiles with priority fallback, cooldowns, retries, vision-aware routing, and structured JSON emotion/gesture output.
- Offline idle queue provides 120+ categorized lines (`studying`, `gaming`, `encouragement`, `flirty`) using a non-repeating shuffle bag, plus synthesized Web Audio SFX (`ui/sfx.js`) and lightweight floating particles (`ui/particles.js`).
- Pinned facts and the latest eight turns per companion identity are stored locally in `memory.json`.
- Targets Windows 11. Capture commands report an explicit unsupported-platform error on other operating systems.
