# AetherMate

A lightweight Windows 11 desktop companion built with Tauri 2, Rust, and a vanilla JavaScript UI. The UI, avatar renderer, and packaged frontend assets run locally. Gemini requests require an internet connection and a Gemini API key; no local AI model runs in the background.

## Requirements

- Windows 11, WebView2 Runtime, and the Visual Studio 2022 C++ build tools (MSVC).
- Rust stable with the MSVC target.
- Node.js 20 or newer and npm.
- Tauri CLI 2 (included as a local npm dependency; no Cargo CLI install required).
- A Google Gemini API key for AI responses.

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

The generated MSI/NSIS installer is written under `src-tauri\target\release\bundle\`.

## First use and privacy

Open Settings (gear icon), paste your Gemini API key, choose an avatar/mode, then select **Save settings**. The key is stored in the user's local AetherMate application-data `config.json` file. Treat that file as sensitive; it is not encrypted by the app.

The master switch, Mic, Camera, Observer, and click-through all start off on every launch. Enable only the devices you intend to use:

- Choose an input device in Settings. Push-to-talk defaults to **Right Ctrl** and can be rebound to Right Alt, Caps Lock, V, or F12. The mic stream opens while recording and closes when recording ends or Mic/Companion is turned off.
- **Continuous Listening** is OFF by default. When enabled with Companion and Mic on, lightweight RMS VAD sends a voice segment after the configured silence timeout. It pauses microphone capture during TTS playback.
- The camera is opened for one still frame per interaction only when Camera is enabled; it is closed immediately after that frame is read.
- Observer captures a single downscaled display image on **F8**. While enabled it also captures at the configured 10–20 second interval and requests a brief response. This is not a continuous screen recording.
- Turning off the master switch or mic stops the active microphone stream.

Voice capture records up to 20 seconds per segment. The app does not continuously capture camera or desktop frames. AI interaction, audio, and images leave the device only when the corresponding feature is enabled and an interaction is submitted. Continuous Listening must be explicitly enabled.

Edge Neural TTS is the default when the `edge-tts` command is installed; its speech synthesis requires internet access and sends reply text to Microsoft's speech service. Install it with `python -m pip install edge-tts`. If it is unavailable, AetherMate falls back to Windows SAPI. For offline Piper, choose **Custom Piper** and set the `piper.exe` and `.onnx` voice model paths in Settings.

## Custom avatar models

In development the app creates `models\2d\` and `models\3d\` under the project root. In an installed build the folders are created under `%APPDATA%\com.aethermate.desktop\models\`, which is writable for the current user.

### 2D PNG pack

Create `models\2d\<pack-name>\config.json`. Add transparent PNG layers and reference filenames from the config:

```json
{
  "name": "My Avatar",
  "idle": "idle.png",
  "blink": "blink.png",
  "talk": "talk.png",
  "happy": "happy.png",
  "excited": "excited.png",
  "blush": "blush.png",
  "sad": "sad.png",
  "encouraging": "encouraging.png"
}
```

All referenced images must be PNG files stored in that same pack folder. Layers are optional; the procedural character remains the fallback for missing layers. Restart AetherMate or reopen it to rescan the folder.

### 3D VRM

Drop a `.vrm` file into `models\3d\` (for example `models\3d\my-companion.vrm`). Select it in Settings and choose **3D Desktop**. Three.js and `@pixiv/three-vrm` are bundled with the frontend; the renderer is capped at the selected FPS (maximum 30) and is disposed when returning to 2D.

## Keyboard and controls

- **F8**: capture one screenshot and ask for a brief game reaction, if Observer and the master switch are enabled.
- **F9**: toggle click-through without needing to click the overlay.
- **Push-to-talk**: the configurable key selected in Settings (Right Ctrl by default).
- **Right-click menu**: toggle Continuous Listening without opening Settings.
- **Click-through**: toggle from the footer. When enabled, mouse input passes through the overlay; use the app's normal window controls only after switching it off.
- **Opacity and lip-sync**: chat/avatar/glass opacity, blur, playback sensitivity, and mouth delay are adjustable in Settings.

## Implementation notes

- Gemini model name is configured as `gemini-4-hydrogen` and requests ask for low thinking and strict JSON output.
- UI and bundled renderer dependencies work offline after the build. Gemini AI responses still require network access.
- Neural Edge TTS applies emotion-specific rate, pitch, and volume. SAPI remains an offline fallback; Piper can be configured as a local engine. Lip-sync amplitude is measured from decoded playback audio in small chunks and does not use GPU analysis.
- Pinned facts and the latest eight turns per companion identity are stored locally in `memory.json`; the Settings panel can add, remove, or clear pinned facts.
- Provider model discovery fetches `/models` for Groq, OpenRouter, and OpenAI-compatible API profiles.
- This targets Windows. Capture commands report an explicit unsupported-platform error on other operating systems.
