// Every sound is made here from oscillators and noise: no recordings, nothing to license.
export const note = (n) => 440 * 2 ** ((n - 69) / 12);
export class Band {
  /** `context` may be an OfflineAudioContext, so a passage can be measured without speakers. */
  constructor(context) {
    const c = this.c = context, size = c.sampleRate * 2; this.noise = c.createBuffer(1, size, c.sampleRate); const d = this.noise.getChannelData(0); for (let i = 0; i < size; i++) d[i] = Math.random() * 2 - 1;
    this.master = c.createGain(); this.master.gain.value = 1.5; const squeeze = c.createDynamicsCompressor(); squeeze.threshold.value = -16; squeeze.ratio.value = 5; squeeze.attack.value = .004; squeeze.release.value = .18; const half = c.createGain(), soft = c.createWaveShaper(); half.gain.value = .5; soft.curve = Float32Array.from({ length: 1025 }, (_, i) => Math.tanh((i / 512 - 1) * 2)); this.master.connect(squeeze).connect(half).connect(soft).connect(c.destination);
    const room = c.createConvolver(), tail = c.createBuffer(2, c.sampleRate * 2.2, c.sampleRate); for (let k = 0; k < 2; k++) { const t = tail.getChannelData(k); for (let i = 0; i < t.length; i++) t[i] = (Math.random() * 2 - 1) * (1 - i / t.length) ** 3.2; } room.buffer = tail;
    this.wet = c.createGain(); this.wet.gain.value = .2; this.wet.connect(room).connect(this.master);
  }
  get now() { return this.c.currentTime; }
  out(level, at, attack, length, wet = .5, pan = 0) { const c = this.c, g = c.createGain(), p = c.createStereoPanner(); p.pan.value = Math.max(-1, Math.min(1, pan)); g.gain.setValueAtTime(0, at); g.gain.linearRampToValueAtTime(level, at + attack); g.gain.exponentialRampToValueAtTime(.0004, at + attack + length); g.connect(p); p.connect(this.master); if (wet) { const w = c.createGain(); w.gain.value = wet; p.connect(w).connect(this.wet); } return g; }
  tone(type, f, at, length, to, bend) { const o = this.c.createOscillator(); o.type = type; o.frequency.setValueAtTime(f, at); if (bend) o.frequency.exponentialRampToValueAtTime(bend, at + length); o.connect(to); o.start(at); o.stop(at + length + .1); }
  hiss(at, length, to, type, from, end, q = 1) { const s = this.c.createBufferSource(), f = this.c.createBiquadFilter(); s.buffer = this.noise; s.loop = true; f.type = type; f.Q.value = q; f.frequency.setValueAtTime(from, at); f.frequency.exponentialRampToValueAtTime(end, at + length); s.connect(f).connect(to); s.start(at, Math.random()); s.stop(at + length + .1); }
  /** A wooden bar struck with a soft mallet. */
  mallet(n, at = this.now, level = .3, pan = 0) { const f = note(n); this.tone("sine", f, at, 1, this.out(level, at, .003, .9, .6, pan)); this.tone("sine", f * 3.93, at, .2, this.out(level * .3, at, .002, .13, .3, pan)); this.hiss(at, .02, this.out(level * .25, at, .001, .02, 0, pan), "bandpass", 2400, 1800); }
  bell(n, at = this.now, level = .16, pan = 0) { const f = note(n); for (const [k, v, t] of [[1, 1, 2.2], [2.01, .5, 1.5], [2.99, .28, 1], [4.2, .2, .6], [5.4, .1, .4]]) this.tone("sine", f * k, at, t, this.out(level * v, at, .002, t, .9, pan)); }
  bass(n, at = this.now, length = .5, level = .3) { const g = this.out(level, at, .01, length, .05); this.tone("triangle", note(n), at, length, g); this.tone("sine", note(n - 12), at, length, g); }
  pad(notes, at, length, level = .05) { const c = this.c, f = c.createBiquadFilter(), g = c.createGain(); f.type = "lowpass"; f.frequency.setValueAtTime(420, at); f.frequency.linearRampToValueAtTime(1300, at + length * .5); f.frequency.linearRampToValueAtTime(420, at + length); g.gain.setValueAtTime(0, at); g.gain.linearRampToValueAtTime(level, at + length * .3); g.gain.setValueAtTime(level, at + length * .7); g.gain.linearRampToValueAtTime(0, at + length * 1.1); f.connect(g); g.connect(this.master); g.connect(this.wet); for (const n of notes) for (const d of [-5, 5]) { const o = c.createOscillator(); o.type = "sawtooth"; o.frequency.value = note(n); o.detune.value = d; o.connect(f); o.start(at); o.stop(at + length * 1.1 + .05); } }
  kick(at = this.now, level = .5) { this.tone("sine", 130, at, .22, this.out(level, at, .002, .2, .02), 42); }
  hat(at = this.now, level = .06, length = .04) { this.hiss(at, length, this.out(level, at, .001, length, .1, .2), "highpass", 7800, 8200); }
  clap(at = this.now, level = .16) { for (const d of [0, .012, .026]) this.hiss(at + d, .1, this.out(level, at + d, .001, d ? .13 : .03, .5), "bandpass", 1500, 1200, .9); }
  thud(at = this.now, level = .4, f = 95) { this.tone("sine", f, at, .16, this.out(level, at, .002, .14, .15), f * .5); this.hiss(at, .05, this.out(level * .3, at, .001, .045, .1), "lowpass", 900, 200); }
  tick(at = this.now, level = .12, f = 2600, pan = 0) { this.tone("square", f, at, .012, this.out(level * .5, at, .001, .014, .1, pan)); this.hiss(at, .015, this.out(level, at, .001, .015, .1, pan), "bandpass", f, f * .8, 3); }
  whoosh(at = this.now, length = .4, level = .2, up = true, pan = 0) { this.hiss(at, length, this.out(level, at, length * .45, length * .6, .3, pan), "bandpass", up ? 380 : 2600, up ? 2800 : 340, .8); }
  rip(at = this.now, level = .2, pan = 0) { this.hiss(at, .05, this.out(level * (.5 + Math.random() * .5), at, .002, .05, .15, pan), "bandpass", 2200 + Math.random() * 2600, 1600 + Math.random() * 1600, 1.4); }
  shine(at = this.now, level = .07, root = 84) { [0, 4, 7, 11, 14, 19].forEach((k, i) => this.bell(root + k, at + i * .055, level * (1 - i * .08), i / 5 - .5)); }
}
/** Sound that waits for the first touch, as browsers ask, and remembers whether it is wanted. */
export class Player {
  constructor(button) { this.on = true; this.button = button; button.addEventListener("click", (e) => { e.stopPropagation(); this.on = !this.on; this.show(); if (this.on) this.wake(); else this.band?.c.suspend(); }); for (const k of ["pointerdown", "keydown"]) addEventListener(k, () => this.on && this.wake(), { capture: true }); document.addEventListener("visibilitychange", () => document.hidden ? this.band?.c.suspend() : this.on && this.band?.c.resume()); this.show(); }
  show() { this.button.setAttribute("aria-pressed", this.on); }
  wake() { if (!this.band) this.band = new Band(new AudioContext()); if (this.band.c.state !== "running") this.band.c.resume(); }
  /** The band when it can be heard. */
  get live() { return this.on && this.band?.c.state === "running" ? this.band : null; }
}
