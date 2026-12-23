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
  blinkTalk: "./default-avatar/blink_talk.png"
};

function lerp(a, b, t) {
  return a + (b - a) * t;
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
    this.images = new Map();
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

    // Cross-fade state (100 ms smooth expression swap)
    this.activeSprite = null;
    this.prevSprite = null;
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

  triggerBounce(amplitude = 0.055) {
    this.bounceAmp = Math.max(this.bounceAmp, amplitude);
    this.bouncePhase = 0;
  }

  triggerHoverExpression(expression, durationMs = 2000) {
    this.hoverOverride = expression;
    this.hoverOverrideUntil = performance.now() + durationMs;
    this.triggerBounce(0.042);
  }

  updatePointer(clientX, clientY) {
    const rect = this.canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const nx = ((clientX - rect.left) / rect.width) * 2 - 1;
    const ny = ((clientY - rect.top) / rect.height) * 2 - 1;
    this.pointerX = Math.max(-1, Math.min(1, nx));
    this.pointerY = Math.max(-1, Math.min(1, ny));

    // Top-head hover = headpat zone
    if (!this.ecoPaused && ny < -0.25 && ny > -0.92 && Math.abs(nx) < 0.52) {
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
    this.images.clear();
    this.activeSprite = null;
    this.prevSprite = null;
    if (pack) {
      await Promise.all(
        Object.entries(pack)
          .filter(([key, value]) => key !== "name" && value)
          .map(
            ([key, url]) =>
              new Promise((resolve) => {
                const image = new Image();
                image.onload = () => {
                  this.images.set(key, image);
                  resolve();
                };
                image.onerror = () => resolve();
                image.src = url;
              })
          )
      );
    }
    this.draw();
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

  pickSprite(blinking, talking) {
    const hoverActive = this.hoverOverride && performance.now() < this.hoverOverrideUntil;
    const expr = hoverActive && this.hoverOverride !== "blink" ? this.hoverOverride : this.emotion;

    if (blinking && talking && this.images.has("blinkTalk")) {
      return this.images.get("blinkTalk");
    }
    if (talking && this.images.has("talk")) {
      return this.images.get("talk");
    }
    if (blinking && this.images.has("blink")) {
      return this.images.get("blink");
    }
    if (this.images.has(expr)) {
      return this.images.get(expr);
    }
    return this.images.get("idle") || null;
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

    // Smooth cursor parallax
    const pFactor = 1 - Math.exp(-6 * delta);
    this.parallaxX = lerp(this.parallaxX, this.ecoPaused ? 0 : this.pointerX, pFactor);
    this.parallaxY = lerp(this.parallaxY, this.ecoPaused ? 0 : this.pointerY, pFactor);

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
    const nextSprite = this.pickSprite(blinking, talking);
    if (!nextSprite) return;

    if (nextSprite !== this.activeSprite) {
      this.prevSprite = this.activeSprite;
      this.activeSprite = nextSprite;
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
