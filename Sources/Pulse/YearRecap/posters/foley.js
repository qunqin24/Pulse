// The poster has its own fader. A manual page turn cuts even a scan or a
// flywheel that's still running, without touching the band's beat or reverb.
const active = new WeakMap();

export function foley(band, page, at, restart) {
  const old = active.get(band);
  if (old && old.page === page && !restart) return old;
  if (old) {
    old.bus.gain.setValueAtTime(1, at);
    old.bus.gain.linearRampToValueAtTime(0, at + .012);
  }
  const next = new Foley(band, page);
  active.set(band, next);
  return next;
}

class Foley {
  constructor(band, page) {
    this.page = page;
    this.c = band.c;
    this.noise = band.noise;
    // Keep the envelope samples separate. Starting a buffer source can
    // detach the typed array returned by getChannelData().
    this.grain = this.noise.getChannelData(0).slice(0, 2048);
    this.bus = this.c.createGain();
    this.bus.connect(band.master);
    const room = this.c.createGain();
    room.gain.value = .24;
    this.bus.connect(room).connect(band.wet);
    this.offset = 0;
  }

  voice(t, duration, pan, end = pan) {
    const env = this.c.createGain(), position = this.c.createStereoPanner();
    position.pan.setValueAtTime(pan, t);
    if (pan !== end) position.pan.linearRampToValueAtTime(end, t + duration);
    env.connect(position).connect(this.bus);
    return env;
  }

  // A damped resonance. Flex is the extra pitch at first contact, gone in
  // milliseconds. The body of the sound stays still instead of sliding.
  mode(t, hz, duration, level, pan = 0, flex = 0) {
    const osc = this.c.createOscillator(), env = this.voice(t, duration, pan);
    osc.frequency.setValueAtTime(hz * (1 + flex), t);
    if (flex) osc.frequency.setTargetAtTime(hz, t, Math.min(.024, duration / 12));
    env.gain.setValueAtTime(0, t);
    env.gain.linearRampToValueAtTime(level, t + Math.min(.004, duration * .04));
    env.gain.exponentialRampToValueAtTime(.0001, t + duration);
    osc.connect(env);
    osc.start(t);
    osc.stop(t + duration);
  }

  // Move filtered noise through the stereo field. Grain breaks up the
  // surface into short irregular catches, from satin to adhesive tape.
  rub(t, duration, level, low, high, pan, end, peak = .4, grain = 0) {
    const s = this.c.createBufferSource(), filter = this.c.createBiquadFilter();
    const env = this.voice(t, duration, pan, end);
    s.buffer = this.noise;
    s.loop = true;
    this.offset = (this.offset + .381966) % 1;
    filter.type = "bandpass";
    filter.Q.value = .85 + grain;
    filter.frequency.setValueAtTime(low, t);
    filter.frequency.exponentialRampToValueAtTime(high, t + duration);
    const steps = Math.ceil(48 + duration * 460 * grain);
    const curve = new Float32Array(steps + 1);
    const noise = this.grain, start = Math.floor(this.offset * noise.length);
    for (let i = 1; i < steps; i++) {
      const u = i / steps, a = u < peak ? u / peak : (1 - u) / (1 - peak);
      const grit = Math.abs(noise[(start + i) % noise.length]);
      curve[i] = level * a * a * (3 - 2 * a) * (1 + grain * (3 * grit ** 4 - .6));
    }
    env.gain.setValueCurveAtTime(curve, t, duration);
    s.connect(filter).connect(env);
    s.start(t, this.offset);
    s.stop(t + duration);
  }

  // Two contacts: the latch and a smaller rebound in its housing.
  latch(t, level, pan = 0, size = 1) {
    this.mode(t, 435 / size, .079 * size, .22 * level, pan, .24);
    this.mode(t, 1183 / size, .038 * size, .11 * level, pan);
    this.rub(t, .022 * size, .34 * level, 3200 / size, 860 / size, pan, pan, .09, .45);
    this.mode(t + .017 * size, 749 / size, .046 * size, .1 * level, pan);
  }

  // A key on paper: only breath and felt, no pitch, so a page of them never becomes a tune.
  key(t, level, pan = 0, size = 1) {
    this.rub(t, .016, .3 * level, 2900 / size, 1500 / size, pan, pan, .08, .3);
    this.rub(t + .003, .034, .34 * level, 460 / size, 210 / size, pan, pan, .1);
  }

  // Card stock bends, skates, then brushes against the stack.
  sheet(t, duration, level, from, to, grain = .65) {
    this.rub(t, duration, .41 * level, 640, 270, from, to, .36, grain * .4);
    this.rub(t + duration * .06, duration * .84, .18 * level, 1750, 4200, from, to, .24, grain);
    this.rub(t + duration * .58, duration * .42, .17 * level, 2650, 720, to, to, .21, grain);
  }

  // Low pressure plus a shorter, audible midrange for small speakers.
  press(t, level = 1, pan = 0, size = 1) {
    this.mode(t, 83 / size, .48 * size, .32 * level, pan, .88);
    this.mode(t + .004, 187 / size, .22 * size, .17 * level, pan, .32);
    this.rub(t, .096, .35 * level, 1350, 240, pan, pan, .055, .35);
    this.latch(t + .009, .76 * level, pan, 1.52 * size);
  }

  // Thin metal under tension, with the two edges ringing independently.
  foil(t, level, pan = 0) {
    this.mode(t, 893, .69, .066 * level, pan);
    this.mode(t + .007, 1462, .46, .047 * level, pan - .15);
    this.mode(t + .016, 2331, .38, .026 * level, pan + .15);
    this.rub(t, .18, .062 * level, 4900, 2300, pan, pan, .08, .35);
  }
}
