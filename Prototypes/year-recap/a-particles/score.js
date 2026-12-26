// What is heard. Cues sit at the very moments things move on screen; a quiet band plays underneath and gains or loses parts from page to page.
import * as D from "./data.js";
const PENTA = [57, 60, 62, 64, 67, 69, 72, 74, 76, 79, 81, 84, 86, 88], up = (k) => PENTA[Math.max(0, Math.min(PENTA.length - 1, Math.round(k)))], clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const tune = (v, low, high, from = 1, to = 11) => up(from + (v - low) / (high - low) * (to - from));
/** The moments at which `value(t)` passes a whole number, no closer together than `gap`. */
const passes = (value, from, to, gap = .03) => { const list = []; let last = Math.floor(value(from)), at = -1; for (let t = from; t <= to; t += .002) { const v = Math.floor(value(t)); if (v !== last) { last = v; if (t - at >= gap) { list.push(t); at = t; } } } return list; };
const inout = (p) => p < .5 ? 4 * p ** 3 : 1 - (-2 * p + 2) ** 3 / 2, out3 = (p) => 1 - (1 - p) ** 3, out5 = (p) => 1 - (1 - p) ** 5, span = (t, a, b) => clamp((t - a) / (b - a));

export function compose(sections, { stops, knocks, reveal }) {
  const cues = sections.map(() => []), add = (i, t, play) => cues[i].push([t, play]);
  // Every line of text and every bar that arrives says so, softly and a step higher than the one before.
  const own = { 3: ".year>div,.year i", 7: ".cells i", 9: ".moments .moments *, .moments>.moments *" };
  sections.forEach((el, i) => { const skip = new Set(own[i] ? el.querySelectorAll(own[i]) : []), seen = new Set(), arrivals = [...el.querySelectorAll("[data-in],[data-pop]")].filter((x) => !skip.has(x)).map((x) => +(x.dataset.in ?? x.dataset.pop)).sort((a, b) => a - b).filter((t) => !seen.has(t.toFixed(2)) && seen.add(t.toFixed(2)));
    if (i !== 10) { let step = 0, before = -9; for (const t of arrivals) { step = t - before > .4 ? 0 : step + 1; before = t; const n = up(5 + step % 7); add(i, t + .06, (b, w) => b.mallet(n, w, .1, (step % 5 - 2) * .15)); } }
    const lines = new Set([...el.querySelectorAll("[data-chars]")].map((x) => +x.dataset.chars)); for (const t of lines) for (let k = 0; k < 7; k++) add(i, t + .08 + k * .06, (b, w) => b.tick(w, .035, 1500 + k * 170, k / 8 - .4));
    for (const x of el.querySelectorAll("[data-grow]")) if (!skip.has(x)) add(i, +x.dataset.grow, (b, w) => b.whoosh(w, .45, .035, true, .2));
    if (i) add(i, 0, (b, w) => { b.whoosh(w, i === 5 ? 1.4 : 1.05, .2, i !== 5); if (i !== 5) b.thud(w + .3, .2, 62); }); });

  // 0. Fluid drains away, then the dots fly in and settle as 2026.
  add(0, .05, (b, w) => b.pad([33, 45, 52, 57], w, 4, .07)); add(0, 1.1, (b, w) => { b.whoosh(w, 1.3, .3); b.tone("sine", 48, w, 1.6, b.out(.25, w, .5, 1, .3), 96); });
  for (let k = 0; k < 34; k++) { const p = (k + 1) / 34, n = up(6 + (k * 5) % 8) + (k % 3 ? 0 : 12); add(0, 1.9 + 1.65 * p ** .8, (b, w) => b.bell(n, w, .012 + .03 * p, Math.sin(k * 2.4) * .8)); }
  add(0, 3.6, (b, w) => { b.kick(w, .75); b.shine(w, .07, 81); });
  // 1. Two reels tick to a stop on 68.
  for (const [k, lines] of [26, 48].entries()) { const end = 2.05 + k * .3; for (const t of passes((t) => out5(span(t, .75, end)) * lines, .75, end, .034)) add(1, t, (b, w) => b.tick(w, .11, k ? 1900 : 2500, k ? .25 : -.25)); }
  add(1, 1.35, (b, w) => b.tone("sawtooth", 110, w, 1, b.out(.018, w, .85, .15, .5), 440)); add(1, 1.75, (b, w) => b.thud(w, .25, 120)); add(1, 2.35, (b, w) => { b.kick(w, .95); b.clap(w, .24); b.bell(69, w, .1); b.shine(w + .05, .08, 81); }); cues[1].push([2.35, null]); add(1, 3.95, (b, w) => { b.bell(76, w, .1); b.bell(81, w + .1, .1); });
  // 2. The year is built month by month, each at the pitch of its use; then down to the busiest day.
  D.months.forEach((v, m) => { const t = .6 + m * .29; add(2, t, (b, w) => { b.mallet(tune(v, 280, 840), w, .24, m / 6 - 1); b.thud(w, .1, 150 - m * 5); }); for (let k = 1; k < 5; k++) add(2, t + k * .055, (b, w) => b.tick(w, .035, 900 + m * 90 + k * 60, m / 6 - 1)); });
  add(2, 5.4, (b, w) => b.whoosh(w, 1.1, .2)); add(2, 6.15, (b, w) => b.thud(w, .5, 80)); add(2, 6.35, (b, w) => { b.bell(81, w, .13); b.bell(88, w + .09, .1); });
  // 3. Twelve rows, twelve notes.
  D.months.forEach((v, m) => { const t = 1.05 + m * .11, same = m && D.leaders[m] === D.leaders[m - 1]; add(3, t, (b, w) => { b.mallet(tune(v, 280, 840), w, .24, m / 6 - 1); if (!same) b.bell(tune(v, 280, 840) + 12, w, .05); }); });
  // 4. Round the dial: an hour a tick, higher where more was used.
  add(4, .2, (b, w) => b.whoosh(w, 2.2, .13, true, -.3)); const hour = (t) => inout(span(t, 1.5, 3.5)) * 23.99; passes(hour, 1.5, 3.5, .02).forEach((t) => { const h = Math.floor(hour(t + .002)); add(4, t, (b, w) => { b.tick(w, .1, h % 6 ? 2300 : 3200, Math.sin(h / 24 * 6.28) * .7); b.mallet(tune(D.hours[h], 0, 256, 1, 11), w, .11, Math.sin(h / 24 * 6.28) * .7); }); }); add(4, 3.45, (b, w) => { b.kick(w, .55); b.bell(69, w, .12); b.bell(76, w + .06, .09); });
  // 5. The band leaves. A clock runs on to 4:37 and strikes four.
  add(5, .3, (b, w) => b.hiss(w, 8, b.out(.022, w, 2, 6, .5), "bandpass", 300, 520, .8)); const quarter = (t) => (21 * 60 + inout(span(t, 1.5, 3.1)) * 457) / 15; passes(quarter, 1.5, 3.1, .028).forEach((t, k) => add(5, t, (b, w) => b.tick(w, .11, k % 2 ? 1900 : 2500, k % 2 ? .3 : -.3))); add(5, 3.1, (b, w) => { b.thud(w, .5, 60); b.bell(57, w, .2); b.bell(69, w, .1); }); for (let k = 1; k < 4; k++) add(5, 3.1 + k * .85, (b, w) => b.bell(57, w, .15 - k * .03));
  // 6. The discs knock as they really land: the bigger, the lower.
  for (const [t, force, r] of knocks) add(6, t, (b, w) => { const v = clamp(force / 2600, .06, 1); b.thud(w, .75 * v ** .7, 24000 / r); b.mallet(up(13 - r / 27), w, .2 * v ** .7); }); add(6, 2.6, (b, w) => b.whoosh(w, .8, .07, true)); add(6, 3.6, (b, w) => b.whoosh(w, .9, .17)); D.models.forEach((_, i) => add(6, 4.25 + i * .12, (b, w) => b.thud(w, .16, 140 - i * 10)));
  // 7. A grid played like a music box: silent where a tool was not used.
  D.tools.forEach((x, i) => x.months.forEach((v, m) => add(7, 1.15 + i * .25 + m * .05, (b, w) => v ? b.mallet(tune(v ** .6, 0, 500 ** .6, 2 + (3 - i), 9 + (3 - i)), w, .1, m / 6 - 1) : b.tick(w, .02, 1200, m / 6 - 1))));
  // 8. Rows of type rush past, a shutter opens, and pulse beats.
  for (let k = 0; k < 5; k++) add(8, .3 + k * .13, (b, w) => b.whoosh(w, .9, .1, k % 2 === 0, k % 2 ? .8 : -.8)); add(8, 1.15, (b, w) => { b.thud(w, .5, 75); b.hiss(w, .3, b.out(.12, w, .01, .28, .3), "bandpass", 3000, 500, 1); }); for (const t of [1.8, 2.06, 2.8, 3.06]) add(8, t, (b, w) => b.tone("sine", 74, w, .3, b.out(t % 1 > .5 || t === 1.8 ? .6 : .42, w, .006, .24, .1), 38)); add(8, 3.4, (b, w) => b.whoosh(w, .9, .17)); D.projects.slice(1).forEach((_, i) => add(8, 4.15 + i * .13, (b, w) => b.thud(w, .14, 130 - i * 8)));
  // 9. Seven stops, each a step up; footsteps between them.
  stops.forEach((t, i) => { add(9, t, (b, w) => { b.mallet(up(3 + i * 1.4), w, .3); b.bell(up(3 + i * 1.4) + 12, w, .07); }); if (i < stops.length - 1) for (let k = 1; k < 4; k++) add(9, t + k * .1375, (b, w) => b.tick(w, .06, k % 2 ? 700 : 900, k % 2 ? .15 : -.15)); }); add(9, stops.at(-1) + .1, (b, w) => b.shine(w, .07, 84));
  // 10. The tide comes in twice; coins count it.
  const slosh = (b, w, d, v) => { b.hiss(w, d, b.out(v, w, d * .4, d * .6, .5), "lowpass", 260, 1100, 1.5); b.hiss(w + .1, d, b.out(v * .5, w + .1, d * .5, d * .6, .5), "bandpass", 700, 300, 2); }; add(10, .4, (b, w) => slosh(b, w, 1.5, .22)); add(10, 2.3, (b, w) => slosh(b, w, 2.3, .4));
  passes((t) => out3(span(t, .45, 1.6)) * 14, .45, 1.6, .045).forEach((t, k) => add(10, t, (b, w) => b.bell(88 + [0, 3, 5][k % 3], w, .03, k % 2 ? .3 : -.3))); passes((t) => out3(span(t, 2.4, 4.2)) * 36, 2.4, 4.2, .045).forEach((t, k) => add(10, t, (b, w) => { b.bell(up(4 + k / 4) + 12, w, .035, k % 2 ? .4 : -.4); b.tick(w, .05, 3600); })); add(10, 4.27, (b, w) => { b.kick(w, .95); b.clap(w, .22); b.shine(w + .04, .1, 81); }); [5.05, 5.55, 5.63, 5.71, 5.79].forEach((t, k) => add(10, t, (b, w) => b.mallet(up(6 + k), w, .1)));
  // 11. The reel slows, the drums roll, the card lands.
  passes((t) => out3(span(t, .7, 2.45)) * 19 + .5, .7, 2.45, .035).forEach((t, k) => add(11, t, (b, w) => { b.tick(w, .15, 1700 + k * 40); b.mallet(up(2 + k % 5), w, .1); })); for (let t = 1.5, k = 0; t < reveal - .06; t += .13 - .075 * k / 14, k++) add(11, t, (b, w) => b.hiss(w, .06, b.out(.03 + .012 * k, w, .002, .06, .2), "bandpass", 1300 + k * 60, 1100, .8)); add(11, 1.5, (b, w) => b.tone("sawtooth", 82, w, reveal - 1.5, b.out(.03, w, reveal - 1.6, .1, .5), 330));
  add(11, reveal, (b, w) => { b.kick(w, 1.1); b.clap(w, .32); b.hiss(w, 1.8, b.out(.14, w, .004, 1.7, .6), "highpass", 5000, 7000); b.shine(w, .13, 81); b.shine(w + .33, .08, 88); b.pad([45, 52, 57, 60, 64, 67], w, 5, .06); }); for (let k = 0; k < 4; k++) add(11, reveal + .02 + k * .16 * (1 + k * .5), (b, w) => b.whoosh(w, .2 + k * .06, .12 - k * .022, k % 2 === 0)); cues[11].push([reveal, null]);
  cues[0].push([3.62, null]); cues[5].push([5.6, null]); for (const list of cues) list.sort((a, b) => a[0] - b[0]); return cues;
}

/** Which parts of the band play: 0 nothing, 1 chords, 2 bass, 3 beat, 4 hats and claps, 5 a tune on top. */
const thick = (i, t, reveal) => i === 0 ? t < 3.6 ? 0 : 1 : i === 1 ? t < 2.3 ? 0 : 3 : i === 5 ? t < .3 || t > 5.5 ? 1 : 0 : i === 10 ? t > 4.2 ? 4 : 2 : i === 11 ? t < reveal ? 0 : t < 12 ? 5 : t < 20 ? 1 : 0 : [0, 3, 3, 4, 4, 0, 4, 5, 5, 4][i];
export class Score {
  constructor(cues, reveal) { Object.assign(this, { cues, reveal, page: -1, next: 0, beat: 60 / 104, step: 0, at: null }); }
  turn(page, t) { this.page = page; this.next = this.cues[page].findIndex(([at]) => at >= t - .001); if (this.next < 0) this.next = this.cues[page].length; if (page === 0 && t < .1) this.at = null; }
  /** Plays what falls due in the next moment. `b` may be missing while it is silent, so that nothing piles up. */
  run(b, page, t, now, ahead = .12) {
    const list = this.cues[page]; while (this.next < list.length && list[this.next][0] < t + ahead) { const [at, play] = list[this.next++], w = now + Math.max(0, at - t); if (play) { if (b && at > t - .1) play(b, w); } else { this.at = w; this.step = 0; } }
    if (!b) { this.at = null; return; } if (this.at === null || this.at < now - .2) this.at = now + .05;
    const CHORDS = [[45, 57, 60, 64, 67], [41, 57, 60, 65, 69], [48, 55, 60, 64, 67], [43, 55, 59, 62, 67]], q = this.beat / 4;
    while (this.at < now + ahead) { const s = this.step % 64, k = s % 16, bar = s >> 4, chord = CHORDS[bar], w = this.at, L = thick(page, t + w - now, this.reveal);
      if (L > 0 && k === 0) b.pad(chord.slice(1), w, this.beat * 4, .022); if (L > 1 && [0, 6, 10].includes(k)) b.bass(chord[0], w, k ? .22 : .42, .2); if (L > 2 && (k === 0 || k === 8 || (k === 14 && bar === 3))) b.kick(w, .32);
      if (L > 3) { if (k % 2 === 0) b.hat(w, k % 4 === 2 ? .034 : .014); if (k === 4 || k === 12) b.clap(w, .07); } if (L > 4 && [0, 3, 6, 8, 11, 14].includes(k)) b.mallet(chord[1 + (k * 3 + bar) % 4] + 12, w, .06, k % 4 ? .4 : -.4);
      this.step++; this.at += q; } }
}
