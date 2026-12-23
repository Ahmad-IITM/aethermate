// Lightweight zero-asset floating particle FX overlay (GPU-composited transform/opacity only).
export class ParticleFx {
  constructor(hostEl) {
    this.host = hostEl;
    this.active = 0;
    this.maxActive = 18;
  }

  burst(kind = "sparkle", count = 3) {
    if (!this.host || this.active >= this.maxActive) return;
    const glyphMap = {
      sparkle: ["✨", "✦", "✧"],
      heart: ["♡", "♥"],
      music: ["♪", "♫"],
      sleepy: ["Zzz", "z"],
      angry: ["💢", "!"],
      surprise: ["!", "?"]
    };
    const glyphs = glyphMap[kind] || glyphMap.sparkle;
    const n = Math.min(count, this.maxActive - this.active);
    for (let i = 0; i < n; i += 1) {
      const el = document.createElement("span");
      el.className = `fx-particle fx-${kind}`;
      el.textContent = glyphs[i % glyphs.length];
      const offsetX = (Math.random() - 0.5) * 90;
      const offsetY = (Math.random() - 0.5) * 28;
      el.style.left = `calc(50% + ${offsetX.toFixed(1)}px)`;
      el.style.top = `calc(28% + ${offsetY.toFixed(1)}px)`;
      el.style.setProperty("--fx-dx", `${((Math.random() - 0.5) * 34).toFixed(1)}px`);
      el.style.setProperty("--fx-dur", `${(1.1 + Math.random() * 0.55).toFixed(2)}s`);
      this.active += 1;
      el.addEventListener(
        "animationend",
        () => {
          el.remove();
          this.active = Math.max(0, this.active - 1);
        },
        { once: true }
      );
      this.host.append(el);
    }
  }
}
