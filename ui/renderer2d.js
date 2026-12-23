const STATES = new Set([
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
  "wink",
  "pout",
  "sleepy"
]);

export const DEFAULT_AVATAR_PACK = {
  name: "Aether (default 2D)",
  idle: "./default-avatar/idle.png",
  blink: "./default-avatar/blink.png",
  talk: "./default-avatar/talk.png",
  blinkTalk: "./default-avatar/blink_talk.png",
  excited: "./default-avatar/excited.png",
  blush: "./default-avatar/blush.png",
  surprised: "./default-avatar/surprised.png",
  wink: "./default-avatar/wink.png",
  pout: "./default-avatar/pout.png",
  sleepy: "./default-avatar/sleepy.png"
};

function lerp(a, b, t) {
  return a + (b - a) * t;
}

function clamp(value, min, max) {
  return Math.max(min, Math.min(max, value));
}

function hexToRgba(hex, alpha) {
  const clean = /^#[0-9a-fA-F]{6}$/.test(hex) ? hex : "#a7e1c4";
  const r = parseInt(clean.slice(1, 3), 16);
  const g = parseInt(clean.slice(3, 5), 16);
  const b = parseInt(clean.slice(5, 7), 16);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

/**
 * Fast separable morphological alpha erosion (horizontal + vertical min filter)
 * to trim leftover white/dark cutout halos without per-frame overhead.
 */
function erodeAlpha(alpha, width, height, radius) {
  const r = Math.max(1, Math.ceil(radius));
  const tmp = new Uint8Array(width * height);
  const out = new Uint8Array(width * height);

  // Horizontal pass
  for (let y = 0; y < height; y += 1) {
    const row = y * width;
    for (let x = 0; x < width; x += 1) {
      let minA = 255;
      const x0 = Math.max(0, x - r);
      const x1 = Math.min(width - 1, x + r);
      for (let kx = x0; kx <= x1; kx += 1) {
        const v = alpha[row + kx];
        if (v < minA) minA = v;
        if (minA === 0) break;
      }
      tmp[row + x] = minA;
    }
  }

  // Vertical pass
  for (let y = 0; y < height; y += 1) {
    const y0 = Math.max(0, y - r);
    const y1 = Math.min(height - 1, y + r);
    for (let x = 0; x < width; x += 1) {
      let minA = 255;
      for (let ky = y0; ky <= y1; ky += 1) {
        const v = tmp[ky * width + x];
        if (v < minA) minA = v;
        if (minA === 0) break;
      }
      out[y * width + x] = minA;
    }
  }
  return out;
}

/**
 * Fast separable 1D box blur on alpha channel (O(W*H) independent of radius).
 */
function boxBlurAlpha(alpha, width, height, radius) {
  const r = Math.max(1, Math.round(radius));
  const tmp = new Uint8Array(width * height);
  const out = new Uint8Array(width * height);
  const span = r * 2 + 1;

  // Horizontal sliding window
  for (let y = 0; y < height; y += 1) {
    const row = y * width;
    let sum = 0;
    for (let k = -r; k <= r; k += 1) {
      sum += alpha[row + clamp(k, 0, width - 1)];
    }
    for (let x = 0; x < width; x += 1) {
      tmp[row + x] = (sum / span) | 0;
      const outIdx = clamp(x - r, 0, width - 1);
      const inIdx = clamp(x + r + 1, 0, width - 1);
      sum += alpha[row + inIdx] - alpha[row + outIdx];
    }
  }

  // Vertical sliding window
  for (let x = 0; x < width; x += 1) {
    let sum = 0;
    for (let k = -r; k <= r; k += 1) {
      sum += tmp[clamp(k, 0, height - 1) * width + x];
    }
    for (let y = 0; y < height; y += 1) {
      out[y * width + x] = (sum / span) | 0;
      const outIdx = clamp(y - r, 0, height - 1);
      const inIdx = clamp(y + r + 1, 0, height - 1);
      sum += tmp[inIdx * width + x] - tmp[outIdx * width + x];
    }
  }
  return out;
}

/**
 * Pre-bake alpha fringe trim (0..4 px) and outer edge feather (0..100%)
 * into an offscreen canvas once per sprite load / debounced slider change.
 */
function processSpriteEdge(image, trimPx, featherPct) {
  const w = image.naturalWidth || image.width;
  const h = image.naturalHeight || image.height;
  if (!w || !h) return image;

  const offscreen = document.createElement("canvas");
  offscreen.width = w;
  offscreen.height = h;
  const octx = offscreen.getContext("2d", { willReadFrequently: true });
  if (!octx) return image;

  octx.clearRect(0, 0, w, h);
  octx.drawImage(image, 0, 0, w, h);

  let imgData;
  try {
    imgData = octx.getImageData(0, 0, w, h);
  } catch {
    // Tainted canvas fallback: keep original image safely
    return image;
  }

  const data = imgData.data;
  const pixelCount = w * h;
  const alpha = new Uint8Array(pixelCount);
  for (let i = 0; i < pixelCount; i += 1) {
    alpha[i] = data[i * 4 + 3];
  }

  let worked = alpha;
  if (trimPx > 0.01) {
    const floorR = Math.floor(trimPx);
    const frac = trimPx - floorR;
    const erodedCeil = erodeAlpha(alpha, w, h, Math.max(1, Math.ceil(trimPx)));
    if (floorR === 0) {
      worked = new Uint8Array(pixelCount);
      for (let i = 0; i < pixelCount; i += 1) {
        worked[i] = (alpha[i] * (1 - frac) + erodedCeil[i] * frac) | 0;
      }
    } else if (frac > 0.01) {
      const erodedFloor = erodeAlpha(alpha, w, h, floorR);
      worked = new Uint8Array(pixelCount);
      for (let i = 0; i < pixelCount; i += 1) {
        worked[i] = (erodedFloor[i] * (1 - frac) + erodedCeil[i] * frac) | 0;
      }
    } else {
      worked = erodedCeil;
    }
  }

  if (featherPct > 0.1) {
    const strength = clamp(featherPct / 100, 0, 1);
    const radius = Math.max(1, Math.round(strength * 6));
    const blur1 = boxBlurAlpha(worked, w, h, radius);
    const blur2 = boxBlurAlpha(blur1, w, h, Math.max(1, Math.round(radius * 0.7)));
    const feathered = new Uint8Array(pixelCount);
    for (let i = 0; i < pixelCount; i += 1) {
      const a = worked[i];
      if (a === 0) {
        feathered[i] = 0;
        continue;
      }
      const b = blur2[i];
      if (b >= 250) {
        // Keep interior pixels 100% opaque and crisp
        feathered[i] = a;
        continue;
      }
      // Smoothstep falloff strictly on the outer cutout boundary
      const t = b / 255;
      const smooth = t * t * (3 - 2 * t);
      const factor = (1 - strength) + strength * smooth;
      feathered[i] = (a * factor) | 0;
    }
    worked = feathered;
  }

  for (let i = 0; i < pixelCount; i += 1) {
    data[i * 4 + 3] = worked[i];
  }
  octx.putImageData(imgData, 0, 0);
  return offscreen;
}

export class Avatar2D {
  constructor(canvas, options = {}) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d", { alpha: true });
    this.onInteract = typeof options.onInteract === "function" ? options.onInteract : null;
    this.emotion = "neutral";
    this.gesture = "idle";
    this.intensity = 0;
    this.talk = 0;
    this.targetTalk = 0;
    this.wasTalking = false;
    this.talkHoldUntil = 0;
    this.talkingLatched = false;
    this.musicEnergy = 0;

    this.pack = null;
    this.rawImages = new Map();
    this.images = new Map();
    this.edgeFeather = 0;
    this.edgeTrim = 0;
    this.edgeGlowEnabled = false;
    this.edgeGlowColor = "#a7e1c4";
    this.edgeBlendTimer = null;
    this.lastBlink = performance.now() + 2400;
    this.blinkUntil = 0;
    this.doubleBlinkPending = false;
    this.frame = 0;
    this.running = false;
    this.lastDraw = 0;
    this.lastTime = performance.now();

    this.scale = 1;
    this.chibiMode = false;
    this.currentScale = 1;
    this.flipX = false;
    this.quality = "med";
    this.fps = 30;
    this.maxFps = 30;
    this.ecoPaused = false;
    this.cursorDisabled = false;

    // Cross-fade state (100 ms smooth expression swap)
    this.activeSprite = null;
    this.prevSprite = null;
    this.activeSpriteKey = null;
    this.prevSpriteKey = null;
    this.fadeStart = 0;
    this.fadeDuration = 100;

    // Procedural fake-Live2D motion state
    this.pointerX = 0; // -1..1
    this.pointerY = 0;
    this.parallaxX = 0;
    this.parallaxY = 0;
    this.bounceAmp = 0;
    this.bouncePhase = 0;

    // Touch / hover state
    this.hoverOverride = null;
    this.hoverOverrideUntil = 0;
    this.lastHeadpatAt = 0;
  }

  setEmotion({ emotion = "neutral", gesture = "idle", intensity = 0 }) {
    this.emotion = STATES.has(emotion) ? emotion : "neutral";
    this.gesture = gesture;
    this.intensity = Math.max(0, Math.min(1, Number(intensity) || 0));
  }

  setAmplitude(value) {
    this.targetTalk = Math.max(0, Math.min(1, Number(value) || 0));
    if (this.targetTalk < 0.02) this.targetTalk = 0;
    const isNowTalking = this.targetTalk > 0.08;
    if (isNowTalking && !this.wasTalking) {
      this.triggerBounce(0.032);
    }
    this.wasTalking = isNowTalking;
  }

  setMusicEnergy(level) {
    this.musicEnergy = Math.max(0, Math.min(1, Number(level) || 0));
  }

  setScale(value) {
    this.scale = Math.max(0.5, Math.min(1.8, Number(value) || 1));
    this.draw();
  }

  setFlipX(flipped) {
    this.flipX = Boolean(flipped);
    this.draw();
  }

  toggleChibi() {
    this.chibiMode = !this.chibiMode;
    this.triggerBounce(0.06);
    this.onInteract?.({ zone: "chibi", active: this.chibiMode });
    return this.chibiMode;
  }

  setQuality(quality = "med", requestedFps = this.maxFps) {
    this.quality = ["high", "med", "low", "lowest"].includes(quality) ? quality : "med";
    this.maxFps = Math.min(60, Math.max(10, Number(requestedFps) || 30));
    const qMax = this.quality === "lowest" ? 15 : this.quality === "low" ? 24 : this.maxFps;
    this.fps = this.ecoPaused ? 15 : Math.min(this.maxFps, qMax);
    this.draw();
  }

  setEcoPaused(paused) {
    this.ecoPaused = Boolean(paused);
    const qMax = this.quality === "lowest" ? 15 : this.quality === "low" ? 24 : this.maxFps;
    this.fps = this.ecoPaused ? 15 : Math.min(this.maxFps, qMax);
  }

  setCursorDisabled(disabled) {
    this.cursorDisabled = Boolean(disabled);
    if (this.cursorDisabled) {
      this.pointerX = 0;
      this.pointerY = 0;
    }
  }

  applyEdgeGlowStyle() {
    if (!this.canvas) return;
    if (this.edgeGlowEnabled) {
      const tint = hexToRgba(this.edgeGlowColor, 0.42);
      this.canvas.style.filter = `drop-shadow(0 0 12px ${tint}) drop-shadow(0 2px 10px rgba(0, 0, 0, 0.28))`;
    } else {
      this.canvas.style.filter = "";
    }
  }

  reprocessAllSprites() {
    const needsBake = this.edgeFeather > 0.1 || this.edgeTrim > 0.01;
    this.images.clear();
    for (const [key, raw] of this.rawImages.entries()) {
      this.images.set(key, needsBake ? processSpriteEdge(raw, this.edgeTrim, this.edgeFeather) : raw);
    }
    this.activeSprite = this.activeSpriteKey ? this.images.get(this.activeSpriteKey) || null : null;
    this.prevSprite = this.prevSpriteKey ? this.images.get(this.prevSpriteKey) || null : null;
    this.draw();
  }

  setEdgeBlend({ feather = 0, trim = 0, glowEnabled = false, glowColor = "#a7e1c4" } = {}, immediate = false) {
    const nextFeather = clamp(Number(feather) || 0, 0, 100);
    const nextTrim = clamp(Number(trim) || 0, 0, 4);
    const nextGlow = Boolean(glowEnabled);
    const nextColor = /^#[0-9a-fA-F]{6}$/.test(glowColor) ? glowColor : "#a7e1c4";

    const bakeChanged = nextFeather !== this.edgeFeather || nextTrim !== this.edgeTrim;
    this.edgeFeather = nextFeather;
    this.edgeTrim = nextTrim;
    this.edgeGlowEnabled = nextGlow;
    this.edgeGlowColor = nextColor;
    this.applyEdgeGlowStyle();

    if (!bakeChanged || !this.rawImages.size) return;
    clearTimeout(this.edgeBlendTimer);
    if (immediate) {
      this.reprocessAllSprites();
    } else {
      this.edgeBlendTimer = setTimeout(() => {
        this.reprocessAllSprites();
      }, 80);
    }
  }

  triggerBounce(amplitude = 0.055) {
    this.bounceAmp = Math.max(this.bounceAmp, amplitude);
    this.bouncePhase = 0;
  }

  triggerHoverExpression(expression, durationMs = 2000) {
    this.hoverOverride = expression;
    this.hoverOverrideUntil = performance.now() + durationMs;
    this.triggerBounce(0.042);
  }

  /**
   * Pick a matching or random expression from the sprites actually present in the loaded pack.
   */
  pickAvailableEmotion(preferred = null) {
    const optionalKeys = ["excited", "blush", "surprised", "wink", "pout", "sleepy", "angry", "happy"];
    const available = optionalKeys.filter((k) => this.images.has(k));
    if (preferred && this.images.has(preferred)) {
      return preferred;
    }
    if (available.length > 0) {
      return available[Math.floor(Math.random() * available.length)];
    }
    return this.images.has("blink") ? "blink" : "idle";
  }

  updatePointer(clientX, clientY, allowHeadpat = true) {
    if (this.cursorDisabled) return;
    const rect = this.canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const nx = ((clientX - rect.left) / rect.width) * 2 - 1;
    const ny = ((clientY - rect.top) / rect.height) * 2 - 1;
    this.pointerX = Math.max(-1, Math.min(1, nx));
    this.pointerY = Math.max(-1, Math.min(1, ny));

    // Top-head hover = headpat zone (disabled during click-through pass-through tracking)
    if (allowHeadpat && !this.ecoPaused && ny < -0.25 && ny > -0.92 && Math.abs(nx) < 0.52) {
      const now = performance.now();
      if (now - this.lastHeadpatAt > 4500) {
        this.lastHeadpatAt = now;
        this.triggerHoverExpression(Math.random() < 0.55 ? "blush" : "happy", 2200);
        this.onInteract?.({ zone: "head" });
      }
    }
  }

  handleTap(clientX, clientY) {
    const rect = this.canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return "torso";
    const nx = ((clientX - rect.left) / rect.width) * 2 - 1;
    const ny = ((clientY - rect.top) / rect.height) * 2 - 1;
    if (ny < -0.22) {
      this.triggerHoverExpression("blush", 2000);
      this.onInteract?.({ zone: "head" });
      return "head";
    }
    if (Math.abs(nx) < 0.45 && ny < 0.28) {
      this.triggerHoverExpression("surprised", 1600);
      this.onInteract?.({ zone: "cheek" });
      return "cheek";
    }
    this.triggerBounce(0.05);
    this.onInteract?.({ zone: "torso" });
    return "torso";
  }

  async setPack(pack) {
    this.pack = pack;
    this.rawImages.clear();
    this.images.clear();
    this.activeSprite = null;
    this.prevSprite = null;
    this.activeSpriteKey = null;
    this.prevSpriteKey = null;
    if (pack) {
      await Promise.all(
        Object.entries(pack)
          .filter(([key, value]) => key !== "name" && value)
          .map(
            ([key, url]) =>
              new Promise((resolve) => {
                const image = new Image();
                image.onload = () => {
                  this.rawImages.set(key, image);
                  resolve();
                };
                image.onerror = () => resolve();
                image.src = url;
              })
          )
      );
    }
    this.applyEdgeGlowStyle();
    this.reprocessAllSprites();
  }

  start() {
    if (this.running) return;
    this.running = true;
    this.lastTime = performance.now();
    const render = (time) => {
      if (!this.running) return;
      this.frame = requestAnimationFrame(render);
      if (time - this.lastDraw >= 1000 / Math.max(10, this.fps)) {
        this.lastDraw = time;
        this.draw(time);
      }
    };
    this.frame = requestAnimationFrame(render);
  }

  stop() {
    this.running = false;
    cancelAnimationFrame(this.frame);
  }

  hasLayeredParts() {
    return this.images.has("body") && (this.images.has("eyes") || this.images.has("mouth") || this.images.has("hair"));
  }

  pickSpriteKey(blinking, talking) {
    const hoverActive = this.hoverOverride && performance.now() < this.hoverOverrideUntil;
    const expr = hoverActive && this.hoverOverride !== "blink" ? this.hoverOverride : this.emotion;

    if (blinking && talking && this.images.has("blinkTalk")) {
      return "blinkTalk";
    }
    if (talking && this.images.has("talk")) {
      return "talk";
    }
    if (blinking && this.images.has("blink")) {
      return "blink";
    }
    if (this.images.has(expr)) {
      return expr;
    }
    return this.images.has("idle") ? "idle" : null;
  }

  pickSprite(blinking, talking) {
    const key = this.pickSpriteKey(blinking, talking);
    return key ? this.images.get(key) || null : null;
  }

  drawImageFitted(ctx, image, cssW, cssH, scaleVal, offsetX, offsetY, tilt, stretchX, stretchY, alpha = 1) {
    const pad = 0.96;
    const baseRatio = Math.min((cssW * pad) / image.width, (cssH * pad) / image.height);
    const ratio = baseRatio * scaleVal;
    const dw = image.width * ratio;
    const dh = image.height * ratio;
    ctx.save();
    ctx.globalAlpha = Math.max(0, Math.min(1, alpha));
    // Anchor at bottom-center for natural breathing & squash-and-stretch
    ctx.translate(cssW / 2 + offsetX, cssH + offsetY);
    if (this.flipX) ctx.scale(-1, 1);
    ctx.rotate(tilt);
    ctx.scale(stretchX, stretchY);
    ctx.drawImage(image, -dw / 2, -dh, dw, dh);
    ctx.restore();
  }

  draw(time = performance.now()) {
    const { ctx, canvas } = this;
    if (!ctx) return;
    const delta = Math.min(0.05, Math.max(0.001, (time - this.lastTime) / 1000));
    this.lastTime = time;

    const nativeDpr = window.devicePixelRatio || 1;
    const dpr =
      this.quality === "high"
        ? Math.min(nativeDpr, 2)
        : this.quality === "low"
          ? 1.0
          : this.quality === "lowest"
            ? 0.75
            : Math.min(nativeDpr, 1.5);
    const rect = canvas.getBoundingClientRect();
    const cssW = Math.max(1, Math.round(rect.width || canvas.width));
    const cssH = Math.max(1, Math.round(rect.height || canvas.height));
    if (canvas.width !== Math.round(cssW * dpr) || canvas.height !== Math.round(cssH * dpr)) {
      canvas.width = Math.round(cssW * dpr);
      canvas.height = Math.round(cssH * dpr);
    }

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = this.quality === "high" ? "high" : this.quality === "med" ? "medium" : "low";
    ctx.clearRect(0, 0, cssW, cssH);

    // Smooth RMS lip-sync envelope
    const envRate = this.targetTalk > this.talk ? 0.65 : 0.45;
    this.talk += (this.targetTalk - this.talk) * envRate;
    if (this.talk < 0.02 && this.targetTalk === 0) this.talk = 0;

    // Smooth chibi scale interpolation
    const desiredScale = this.scale * (this.chibiMode ? 0.62 : 1.0);
    this.currentScale = lerp(this.currentScale, desiredScale, 1 - Math.exp(-8 * delta));

    // Smooth cursor parallax (or gentle autonomous idle sway when cursor is disabled / click-through)
    const pFactor = 1 - Math.exp(-6 * delta);
    const targetPX = this.ecoPaused
      ? 0
      : this.cursorDisabled
        ? Math.sin(time / 1650) * 0.28
        : this.pointerX;
    const targetPY = this.ecoPaused
      ? 0
      : this.cursorDisabled
        ? Math.sin(time / 2300) * 0.14
        : this.pointerY;
    this.parallaxX = lerp(this.parallaxX, targetPX, pFactor);
    this.parallaxY = lerp(this.parallaxY, targetPY, pFactor);

    // Squash-and-stretch bounce decay
    if (this.bounceAmp > 0.001) {
      this.bouncePhase += delta * 18;
      this.bounceAmp *= Math.exp(-7 * delta);
    } else {
      this.bounceAmp = 0;
    }
    const bounceWave = Math.sin(this.bouncePhase) * this.bounceAmp;

    // Hover & blink state
    const hoverActive = this.hoverOverride && time < this.hoverOverrideUntil;
    if (!hoverActive && this.hoverOverride) this.hoverOverride = null;
    // Hysteresis + short hold prevents rapid talk/idle chatter/flickering
    if (this.talk > 0.09) {
      this.talkingLatched = true;
      this.talkHoldUntil = time + 95;
    } else if (this.talk < 0.035 && time >= this.talkHoldUntil) {
      this.talkingLatched = false;
    }
    const talking = this.talkingLatched;
    if (time > this.lastBlink && !this.blinkUntil) {
      this.blinkUntil = time + 140;
      if (this.doubleBlinkPending) {
        this.doubleBlinkPending = false;
        this.lastBlink = time + 2600 + Math.random() * 2200;
      } else {
        this.doubleBlinkPending = Math.random() < 0.18;
        this.lastBlink = time + (this.doubleBlinkPending ? 220 : 2600 + Math.random() * 2200);
      }
    } else if (time >= this.blinkUntil && this.blinkUntil) {
      this.blinkUntil = 0;
    }
    const blinking =
      (this.blinkUntil > 0 && time < this.blinkUntil) ||
      (hoverActive && (this.hoverOverride === "blink" || this.hoverOverride === "wink"));

    // Fake-Live2D breathing, music bob, and gesture motion
    const breathWave = this.running ? Math.sin(time / 950) : 0;
    const musicBob = !this.ecoPaused ? Math.sin(time / 145) * 4.5 * this.musicEnergy : 0;
    const talkBob = this.talk > 0.05 ? Math.sin(time / 120) * 3.0 * this.talk : 0;
    const gestureX = this.running && this.gesture === "tilt" ? Math.sin(time / 500) * 6 * this.intensity : 0;
    const gestureY = this.running && this.gesture === "nod" ? Math.sin(time / 240) * 4 * this.intensity : 0;

    const offsetX = gestureX + this.parallaxX * 6;
    const offsetY = breathWave * 2.2 + gestureY + this.parallaxY * 3.5 + musicBob - talkBob;
    const tilt = this.parallaxX * 0.022 + (this.gesture === "tilt" ? Math.sin(time / 480) * 0.02 : 0);
    const stretchX = 1 + bounceWave * 0.7 - breathWave * 0.006;
    const stretchY = 1 - bounceWave + breathWave * 0.012;

    if (!this.pack || !this.images.size) return;

    // Optional layered modular rendering (body -> eyes -> mouth -> blushOverlay -> hair)
    if (this.hasLayeredParts()) {
      const layers = [
        ["body", 0.5],
        ["eyes", 1.0],
        ["mouth", 1.0],
        ["blushOverlay", 1.0],
        ["hair", 1.35]
      ];
      for (const [key, depth] of layers) {
        const img = this.images.get(key);
        if (!img) continue;
        if (key === "blushOverlay" && this.emotion !== "blush" && (!hoverActive || this.hoverOverride !== "blush")) {
          continue;
        }
        this.drawImageFitted(
          ctx,
          img,
          cssW,
          cssH,
          this.currentScale,
          offsetX * depth,
          offsetY * Math.min(1.15, depth),
          tilt,
          stretchX,
          stretchY,
          1
        );
      }
      return;
    }

    // Flat expression PNGs with 100 ms cross-fade
    const nextKey = this.pickSpriteKey(blinking, talking);
    const nextSprite = nextKey ? this.images.get(nextKey) || null : null;
    if (!nextSprite) return;

    if (nextKey !== this.activeSpriteKey) {
      this.prevSprite = this.activeSprite;
      this.prevSpriteKey = this.activeSpriteKey;
      this.activeSprite = nextSprite;
      this.activeSpriteKey = nextKey;
      this.fadeStart = time;
    }

    const fadeT = this.prevSprite ? Math.min(1, (time - this.fadeStart) / this.fadeDuration) : 1;
    // Draw previous sprite fully opaque underneath so transparent desktop compositing never dips/flickers
    if (fadeT < 1 && this.prevSprite) {
      this.drawImageFitted(ctx, this.prevSprite, cssW, cssH, this.currentScale, offsetX, offsetY, tilt, stretchX, stretchY, 1);
    }
    this.drawImageFitted(ctx, this.activeSprite, cssW, cssH, this.currentScale, offsetX, offsetY, tilt, stretchX, stretchY, fadeT);
  }
}
