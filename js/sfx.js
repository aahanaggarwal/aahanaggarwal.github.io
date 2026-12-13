// Zero-dependency mechanical & shutter Web Audio synthesizer (always on).
class SoundEngine {
  constructor() {
    this.ctx = null;
    this.lastTick = 0;
  }

  ensure() {
    if (!this.ctx) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (!AC) return null;
      this.ctx = new AC();
    }
    if (this.ctx.state === "suspended") {
      this.ctx.resume().catch(() => {});
    }
    return this.ctx;
  }

  tick(pitch = 1.0, vol = 0.026) {
    const now = performance.now();
    if (now - this.lastTick < 26) return;
    this.lastTick = now;
    const ctx = this.ensure();
    if (!ctx) return;
    const t = ctx.currentTime;

    const osc = ctx.createOscillator();
    const flt = ctx.createBiquadFilter();
    const g = ctx.createGain();
    osc.type = "triangle";
    osc.frequency.setValueAtTime(1600 * pitch, t);
    osc.frequency.exponentialRampToValueAtTime(340 * pitch, t + 0.015);

    flt.type = "bandpass";
    flt.frequency.setValueAtTime(1850 * pitch, t);
    flt.Q.setValueAtTime(2.4, t);

    g.gain.setValueAtTime(0.0001, t);
    g.gain.linearRampToValueAtTime(vol, t + 0.0014);
    g.gain.exponentialRampToValueAtTime(0.0001, t + 0.02);

    osc.connect(flt);
    flt.connect(g);
    g.connect(ctx.destination);
    osc.start(t);
    osc.stop(t + 0.024);
  }

  click(pitch = 1.0) {
    const ctx = this.ensure();
    if (!ctx) return;
    const t = ctx.currentTime;

    const osc = ctx.createOscillator();
    const g = ctx.createGain();
    osc.type = "sine";
    osc.frequency.setValueAtTime(480 * pitch, t);
    osc.frequency.exponentialRampToValueAtTime(125 * pitch, t + 0.032);

    g.gain.setValueAtTime(0.0001, t);
    g.gain.linearRampToValueAtTime(0.044, t + 0.002);
    g.gain.exponentialRampToValueAtTime(0.0001, t + 0.038);

    osc.connect(g);
    g.connect(ctx.destination);
    osc.start(t);
    osc.stop(t + 0.042);

    this.tick(pitch * 1.18, 0.022);
  }

  shutter() {
    this.click(1.22);
    setTimeout(() => this.tick(0.82, 0.032), 30);
  }
}

export const sfx = new SoundEngine();
