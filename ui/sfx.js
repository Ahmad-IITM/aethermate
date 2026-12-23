// Lightweight Web Audio API synthesized SFX & expressive character noises (<10 ms, zero bloat).
export class CompanionSfx {
  constructor() {
    this.ctx = null;
    this.enabled = true;
    this.volume = 0.55;
    this.noiseBuffer = null;
  }

  configure({ enabled = true, volumePercent = 55 } = {}) {
    this.enabled = Boolean(enabled);
    this.volume = Math.max(0, Math.min(1, (Number(volumePercent) || 0) / 100));
  }

  ensureContext() {
    if (!this.enabled || this.volume <= 0.001) return null;
    if (!this.ctx) {
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (!AudioCtx) return null;
      this.ctx = new AudioCtx();
    }
    if (this.ctx.state === "suspended") {
      this.ctx.resume().catch(() => {});
    }
    return this.ctx;
  }

  getNoiseBuffer(ctx) {
    if (this.noiseBuffer && this.noiseBuffer.sampleRate === ctx.sampleRate) {
      return this.noiseBuffer;
    }
    const len = Math.floor(ctx.sampleRate * 0.6);
    const buffer = ctx.createBuffer(1, len, ctx.sampleRate);
    const data = buffer.getChannelData(0);
    for (let i = 0; i < len; i += 1) {
      data[i] = Math.random() * 2 - 1;
    }
    this.noiseBuffer = buffer;
    return buffer;
  }

  tone(startFreq, endFreq, duration, type = "sine", gainScale = 0.14, delay = 0) {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime + delay;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = type;
    osc.frequency.setValueAtTime(Math.max(40, startFreq), now);
    osc.frequency.exponentialRampToValueAtTime(Math.max(40, endFreq), now + duration);
    const peak = this.volume * gainScale;
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.linearRampToValueAtTime(peak, now + Math.min(0.015, duration * 0.25));
    gain.gain.exponentialRampToValueAtTime(0.0001, now + duration);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + duration + 0.02);
  }

  breathNoise(duration, startCutoff, endCutoff, gainScale = 0.09, delay = 0) {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime + delay;
    const src = ctx.createBufferSource();
    src.buffer = this.getNoiseBuffer(ctx);
    const filter = ctx.createBiquadFilter();
    filter.type = "bandpass";
    filter.Q.value = 1.6;
    filter.frequency.setValueAtTime(startCutoff, now);
    filter.frequency.exponentialRampToValueAtTime(Math.max(120, endCutoff), now + duration);
    const gain = ctx.createGain();
    const peak = this.volume * gainScale;
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.linearRampToValueAtTime(peak, now + duration * 0.22);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + duration);
    src.connect(filter);
    filter.connect(gain);
    gain.connect(ctx.destination);
    src.start(now);
    src.stop(now + duration + 0.03);
  }

  // UI & interaction SFX
  playHover() {
    this.tone(540, 760, 0.08, "sine", 0.08);
  }

  playBoop() {
    // Cute springy boop (slightly punchier so it's always audible)
    this.tone(360, 740, 0.11, "triangle", 0.22);
    this.tone(640, 490, 0.07, "sine", 0.12, 0.055);
  }

  playIdleChime() {
    this.tone(659, 660, 0.16, "sine", 0.07, 0);
    this.tone(988, 990, 0.22, "sine", 0.055, 0.07);
  }

  playSparkle() {
    // Blush / flirty sparkle arpeggio
    const notes = [880, 1108, 1318, 1760];
    notes.forEach((freq, i) => {
      this.tone(freq, freq * 1.03, 0.14, "sine", 0.055, i * 0.045);
    });
  }

  playPttStart() {
    this.tone(520, 680, 0.045, "triangle", 0.09);
  }

  playPttStop() {
    this.tone(640, 420, 0.05, "triangle", 0.08);
  }

  playError() {
    this.tone(240, 175, 0.11, "sine", 0.085);
    this.tone(180, 145, 0.12, "sine", 0.07, 0.09);
  }

  // Expressive character noises (synthesized — no heavy audio files)
  playGiggle() {
    const pitches = [620, 740, 680];
    pitches.forEach((p, i) => {
      this.tone(p, p + 120, 0.075, "sine", 0.085, i * 0.095);
      this.breathNoise(0.06, 1500, 1100, 0.045, i * 0.095);
    });
  }

  playLaugh() {
    const pitches = [540, 660, 600, 720];
    pitches.forEach((p, i) => {
      this.tone(p, p + 90, 0.09, "triangle", 0.075, i * 0.11);
      this.breathNoise(0.08, 1400, 900, 0.055, i * 0.11);
    });
  }

  playGrin() {
    // Cheeky smug ascending chirp
    this.tone(420, 610, 0.08, "triangle", 0.075, 0);
    this.tone(610, 760, 0.09, "sine", 0.065, 0.065);
  }

  playExhale() {
    // Soft relaxed character exhale
    this.breathNoise(0.32, 1300, 480, 0.085);
  }

  playHum() {
    // Soft cozy 3-note melodic hum ("hmm-hm~")
    const notes = [330, 392, 370];
    notes.forEach((freq, i) => {
      this.tone(freq, freq * 1.02, 0.19, "sine", 0.075, i * 0.2);
      this.breathNoise(0.16, 850, 620, 0.025, i * 0.2);
    });
  }

  playRandomAmbient() {
    const roll = Math.random();
    if (roll < 0.30) this.playHum();
    else if (roll < 0.55) this.playGiggle();
    else if (roll < 0.72) this.playLaugh();
    else if (roll < 0.88) this.playExhale();
    else this.playGrin();
  }

  playSad() {
    // Gentle descending soft sigh / whimper tone
    this.tone(420, 290, 0.24, "sine", 0.08, 0);
    this.breathNoise(0.28, 950, 380, 0.06, 0.04);
  }

  playSurprised() {
    // Quick perk-up "oh!" chirp
    this.tone(480, 880, 0.09, "sine", 0.095);
  }

  playEmotionCue(emotion = "neutral") {
    const roll = Math.random();
    switch (emotion) {
      case "happy":
        if (roll < 0.45) this.playGiggle();
        else if (roll < 0.8) this.playGrin();
        else this.playHover();
        break;
      case "excited":
        if (roll < 0.5) this.playLaugh();
        else this.playGiggle();
        break;
      case "blush":
        if (roll < 0.55) this.playSparkle();
        else this.playGiggle();
        break;
      case "blink":
        this.playGrin();
        break;
      case "sad":
        this.playSad();
        break;
      case "surprised":
        this.playSurprised();
        break;
      case "calm":
      case "thinking":
        if (roll < 0.55) this.playExhale();
        else this.playIdleChime();
        break;
      case "encouraging":
        if (roll < 0.5) this.playGrin();
        else this.playIdleChime();
        break;
      default:
        break;
    }
  }
}
