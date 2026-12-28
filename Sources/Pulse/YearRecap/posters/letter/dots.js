// 713 stars, one for every star Pulse had when the letter was written. They come out of the envelope and stay to the
// end: each sheet is another shape for the same stars, so a picture flies apart and lands as the next one.
// A scene is a function of (which star, seconds into the sheet), in the stage's 1080 × 1920.
import { DAY, STARS, HELPERS, L } from "./words.js";
import { sans } from "../../shared/words.js";

export const N = 713;
const TAU = Math.PI * 2, INK = [27, 27, 30], LIME = [200, 240, 60], DARK = [157, 196, 26], PAPER = [245, 245, 241], GREY = [150, 150, 143], PINK = [249, 24, 128];
const clamp = (v) => v < 0 ? 0 : v > 1 ? 1 : v, out = (v) => 1 - (1 - clamp(v)) ** 3, both = (v) => (v = clamp(v), v * v * (3 - 2 * v)), mix = (a, b, k) => a + (b - a) * k;
const h = (i, k = 0) => { const v = Math.sin(i * 12.9898 + k * 78.233) * 43758.5453; return v - Math.floor(v); };
/** From a picture's 912 × 700 to the stage; `letter.css` scales `.art` by the same amount. */
export const at = (x, y) => [540 + (x - 456) * 1.118, 190 + y * 1.118];
const path = (points) => { const p = points.map(([x, y]) => at(x, y)), steps = [0]; for (let i = 1; i < p.length; i++) steps.push(steps[i - 1] + Math.hypot(p[i][0] - p[i - 1][0], p[i][1] - p[i - 1][1])); const all = steps.at(-1);
  return (u) => { const d = (u - Math.floor(u)) * all; let i = 1; while (steps[i] < d) i++; const k = (d - steps[i - 1]) / (steps[i] - steps[i - 1]); return [mix(p[i - 1][0], p[i][0], k), mix(p[i - 1][1], p[i][1], k)]; }; };
const frame = (x, y, w, ht) => path([[x, y], [x + w, y], [x + w, y + ht], [x, y + ht], [x, y]]);

const DAYS = STARS.flatMap(({ at: day, n }) => Array(n).fill(day)), SPIKE = DAYS.indexOf(21), SPIKE_END = DAYS.lastIndexOf(21);
export const star = (i) => at(40 + DAYS[i] / 118 * 832, 600 - (i + 1) / N * 500);
// The reader's hours on that day, and the author's commits, which are real.
const HOURS = DAY?.hours ?? [], COMMITS = DAY?.commits ?? [], OWN = COMMITS.length;
// One line from midnight to midnight, by the reader's clock. Every hour is a column: the reader's stars stand on the line, the author's commits hang from it.
const stack = (list, wide, pitch, tall, rows = Math.ceil(Math.max(1, ...Object.values(list.reduce((n, x) => (n[x] = (n[x] ?? 0) + 1, n), {}))) / wide)) => { const seen = {}; return list.map((hour) => { const k = seen[hour] = (seen[hour] ?? -1) + 1; return [hour, (k % wide - (wide - 1) / 2), Math.floor(k / wide) * Math.min(pitch, tall / rows)]; }); };
const mine = stack(COMMITS.map(Math.floor), OWN > 6 ? 3 : 1, OWN > 6 ? 13 : 28, 120), yours = (() => { const all = HOURS.reduce((a, b) => a + b, 0), room = N - OWN, list = []; if (!all) return list; HOURS.forEach((v, hour) => { for (let k = 0; k < (v && Math.max(1, Math.round(v / all * room))); k++) list.push(hour); }); const top = HOURS.indexOf(Math.max(...HOURS)); while (list.length < room) list.push(top); while (list.length > room) list.splice(list.indexOf(top), 1); return stack(list, 3, 10, 225); })();
const column = (hour) => 40 + 832 * (hour + .5) / 24, sweep = (t) => both((t - .7) / 3.4) * 24;
const LAND = [.75, 2.05, 3.45], PRINTS = [[250, 200, 230, 170], [690, 200, 210, 170], [456, 520, 150, 150]];
const WINDOWS = [frame(60, 50, 380, 250), frame(470, 330, 380, 250)], PANEL = frame(40, 60, 832, 560), LAPTOP = path([[120, 30], [792, 30], [792, 560], [872, 620], [832, 660], [80, 660], [40, 620], [120, 560], [120, 30]]);
const ORB = [540, 590], NAMES = [[-1.0, 4], [-.52, 6], [.52, 5], [1.0, 4]].flatMap(([lat, n], row) => Array.from({ length: n }, (_, k) => [lat, k / n * TAU + row * .6]));
const RING = [540, 432];
/** A five-pointed star of radius 1, its corners a little round. */
const STAR = (() => { const p = new Path2D(), pts = Array.from({ length: 10 }, (_, k) => { const a = k * Math.PI / 5 - Math.PI / 2, r = k % 2 ? .5 : 1; return [Math.cos(a) * r, Math.sin(a) * r]; }), mid = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]; p.moveTo(...mid(pts[9], pts[0])); pts.forEach((c, k) => p.arcTo(...c, ...mid(c, pts[(k + 1) % 10]), k % 2 ? .08 : .1)); p.closePath(); return p; })();
const burst = (i, t) => { const shell = i % 7, u = t - shell * .42 - .1, life = 2.9; if (u < 0) return [540, 2000, 0, LIME, 0]; const round = Math.floor(u / life), v = u % life, k = shell + round * 7, x = 110 + h(k, 3) * 860, y = 150 + h(k, 4) * 620, up = .55;
  if (v < up) return [x + Math.sin(i) * 3, mix(1960, y, out(v / up)), 4, PAPER, i < 350 ? .8 : 0]; const w = v - up, a = h(i, 5) * TAU, far = (90 + 190 * Math.sqrt(h(i, 6))) * (1 - Math.exp(-w * 2.6)); return [x + Math.cos(a) * far, y + Math.sin(a) * far + 60 * w * w, 6.5, k % 3 ? LIME : PAPER, clamp(1.5 - w * .72)]; };

/** `s` is when each line of the sheet begins. `when` gives a dot its own delay and length for the flight in. */
export const SCENES = {
  post: () => ({ dot(i, t) { const [x, y] = at(498, 594), u = t - 2.95; if (u < 0) return [x, y, 2, PINK, 0]; const a = h(i) * TAU, d = (90 + 820 * h(i, 1)) * (1 - Math.exp(-u * 2.4)); return [x + Math.cos(a) * d + Math.sin(u * .8 + i) * 12, y + Math.sin(a) * d * .95 + Math.cos(u * .7 + i) * 14, 4 + 7 * h(i, 2), i % 3 ? LIME : PINK, clamp(u * 8) * mix(1, .55, clamp(u / 2))]; }}),
  look: () => ({ when: (i) => [h(i) * .35, .8], dot(i, t) { return [...LAPTOP(i / N), 5, i % 4 ? INK : LIME, 1 - clamp((t - 1.25) / .5)]; }}),
  early: () => ({ dot(i, t) { const g = i % 3, [cx, cy, w, ht] = PRINTS[g], u = t - LAND[g], side = Math.floor(h(i) * 4), k = h(i, 1) * 2 - 1, px = side % 2 ? (side - 2) * w : k * w, py = side % 2 ? k * ht : (side - 1) * ht, [x, y] = at(cx + px, cy + py); if (u < 0) return [x, y, 3, INK, 0]; const d = 150 * h(i, 2) * (1 - Math.exp(-u * 4)); return [x + (side % 2 ? (side - 2) * d : k * 40 * u), y + (side % 2 ? k * 40 * u : (side - 1) * d) + 60 * u * u, 3 + 6 * h(i, 3), i % 4 ? LIME : INK, clamp(1.35 - u * .8)]; }}),
  // The author, alone, and then everybody.
  crowd: (s) => ({ night: () => true, from: [540, 515], tilt: 1, dot(i, t, m) { const k = out((t - s[1] - i / N * 1.7) / 1.5), rad = 16.6 * Math.sqrt(i + 8) * (1 + (1 - k) * 2.6), a = i * 2.39996 + t * .1 + (1 - k) * 2.4, tilt = .92 + m[1] * .35, z = Math.sin(a) * rad, p = 1 / (1 - z * Math.sin(tilt) * .0007); return [540 + Math.cos(a + m[0] * .4) * rad * p, 515 + z * (.45 + .5 * Math.cos(tilt)) * p, (4.2 + 3.6 * h(i, 1)) * p, i % 9 ? PAPER : LIME, k * (.72 + .28 * Math.sin(t * 2 + i))]; },
    over(g, t) { for (let k = 0; k < 2; k++) { const u = (t * .5 + k / 2) % 1; g.strokeStyle = `rgba(200,240,60,${(1 - u) * .5})`; g.lineWidth = 3; g.beginPath(); g.arc(540, 515, 26 + u * 90, 0, TAU); g.stroke(); }
      const r = 27 + Math.sin(t * 3) * 1.5, shut = t % 3.4 > 3.2 ? .15 : 1, look = t > s[1] ? Math.sin(t * 1.3) * 7 : 0; g.fillStyle = "#c8f03c"; g.beginPath(); g.arc(540, 515, r, 0, TAU); g.fill(); g.fillStyle = "#1b1b1e"; for (const side of [-7, 7]) { g.beginPath(); g.roundRect(540 + side + look - 3.5, 515 - 9 * shut, 7, 18 * shut, 3.5); g.fill(); } }}),
  // Every star is its own star, landing on the day it was given.
  firsts: (s) => ({ night: () => true, when: (i) => [.15 + i / N * 2.7, .75], dot(i, t) { const [x, y] = star(i), hit = i >= SPIKE && i <= SPIKE_END; return [x, y, hit ? 7.5 + 3 * Math.max(0, Math.sin(t * 2.6 - (i - SPIKE) * .03)) : 6, hit ? LIME : PAPER, 1]; },
    over(g, t) { const n = Math.min(N, Math.max(0, Math.floor((t - .7) / 2.7 * N))); g.fillStyle = "#f5f5f1"; g.font = '900 150px ' + sans; g.textAlign = "right"; g.fillText(String(n), 995, 775); g.font = '700 40px ' + sans; g.fillText(L.star, 995, 838);
      const u = (t - .7 - SPIKE_END / N * 2.7) / 1.1; if (u > 0 && u < 1) { const [x, y] = star(SPIKE_END); g.strokeStyle = `rgba(200,240,60,${1 - u})`; g.lineWidth = 10 * (1 - u); g.beginPath(); g.arc(x, y, 20 + out(u) * 230, 0, TAU); g.stroke(); } }}),
  // The same day of both, on one line. At the last sentence only the hour they share stays bright.
  day: (s) => ({ size: 1.2, when: (i) => [h(i) * .3, .7], dot(i, t) { const own = i < OWN, [hour, side, up] = own ? mine[i] : yours[i - OWN], on = out((sweep(t) - hour) * .8), rest = DAY.shared === undefined || hour === DAY.shared ? 1 : 1 - .68 * clamp((t - s[2] - .4) * 1.6), [x, y] = at(column(hour) + side * (own ? 11 : 9.5), own ? 484 + up * on : 396 - up * on);
      return own ? [x, y, (OWN > 6 ? 7 : 13) * on, INK, on * rest] : [x, y, mix(2.4, 5.4, on), i % 3 ? LIME : DARK, (.2 + .8 * on) * rest]; },
    over(g, t) { const now = sweep(t), a = clamp(t * 2) * clamp((4.5 - t) * 2), [x, top] = at(40 + 832 * now / 24, 165), low = at(0, 612)[1]; if (a > 0) { g.globalAlpha = a; g.strokeStyle = "#1b1b1e"; g.lineWidth = 4; g.lineCap = "round"; g.beginPath(); g.moveTo(x, top); g.lineTo(x, low); g.stroke(); }
      const k = DAY.shared === undefined ? 0 : out((t - s[2] - .4) * 2), here = Math.min(832, Math.max(80, column(DAY.shared ?? 0)));
      // The hours along the line; those the shared one would cover make room for it.
      g.fillStyle = "#6e6e68"; g.font = '700 29px ' + sans; for (const hour of [0, 6, 12, 18, 24]) { const x = 40 + 832 * hour / 24, middle = hour ? hour === 24 ? x - 32 : x : x + 26; g.globalAlpha = clamp((t - .4) * 2) * (Math.abs(middle - here) < 96 ? 1 - k : 1); g.textAlign = hour ? hour === 24 ? "right" : "center" : "left"; g.fillText(`${hour}:00`, ...at(x, 448)); }
      if (k > 0) { const [px, py] = at(here, 439); g.globalAlpha = k; g.fillStyle = "#1b1b1e"; g.beginPath(); g.roundRect(px - 58, py - 27, 116, 54, 27); g.fill(); g.fillStyle = "#c8f03c"; g.font = '800 32px ' + sans; g.textAlign = "center"; g.fillText(`${DAY.shared}:00`, px, py + 11); } g.globalAlpha = 1; }}),
  // A thought: what became real glows in it, and what was given up falls out of it.
  ideas: (s) => ({ when: (i) => [h(i) * .3, .9], dot(i, t) { const drop = s[1] + 3.1, tail = i >= 640; if (tail) { const k = i % 3, r = [40, 26, 15][k], a = h(i) * TAU, [x, y] = at([190, 130, 92][k], [630, 690, 730][k]); return [x + Math.cos(a) * r, y + Math.sin(a) * r, 3, INK, 1]; }
      if (i % 6 === 0 && t > drop) { const g = i % 12 ? 1 : 0, u = t - drop - .3 - g * .35, [x, y] = at(g ? 640 : 250, g ? 430 : 385); if (u > 0) return [x + (h(i) - .5) * 330 + (h(i, 1) - .5) * 80 * u, y + 40 + 420 * u * u * (.4 + h(i, 2)), 6, i % 3 ? GREY : INK, clamp(1.4 - u)]; }
      const a = i / 640 * TAU + t * .05, r = 1 + .085 * Math.abs(Math.sin(a * 4.5)) + .012 * Math.sin(t * 1.6 + a * 3), [x, y] = at(456 + Math.cos(a) * 425 * r, 300 + Math.sin(a) * 285 * r); return [x, y, 5, i % 5 ? INK : DARK, 1]; }}),
  // Lost in the dark, until two windows light up.
  ports: (s) => { const on = s[1] + .9; return { night: (t) => t < on, from: at(456, 320), when: (i) => [h(i) * .4, 1.6], dot(i, t) { const g = i % 2, k = both((t - s[1] - h(i) * .7) / 1.3), fx = 540 + 620 * Math.sin(t * .11 * (1 + h(i)) + i * 1.7), fy = 540 + 420 * Math.sin(t * .13 * (1 + h(i, 1)) + i * 2.9), u = t - s[2] - g * .3, [x, y] = WINDOWS[g](i / N + t * .02), [cx, cy] = at(g ? 660 : 250, g ? 455 : 175), beat = u > 0 ? .34 * Math.exp(-(u % 1.5) * 2.6) * Math.min(1, (u % 1.5) * 12) : 0; return [mix(fx, x + (x - cx) * beat, k), mix(fy, y + (y - cy) * beat, k), mix(3 + 7 * h(i, 2), 5.5, k), k > .5 ? (i % 4 < 2 ? LIME : DARK) : GREY, mix(.16 + .34 * (Math.sin(t + i) * .5 + .5), 1, k)]; }}; },
  // What one of them liked goes over to the next.
  relay: (s) => ({ when: (i) => [h(i) * .3, .8], dot(i, t) { const head = .5 * both((t - 1.1) / 1.4) + .5 * both((t - s[1] - .4) / 1.4), u = (h(i) + t * .17) % 1, v = Math.min(u, head), leg = v < .5 ? 0 : 1, w = (v - leg * .5) * 2, late = clamp((t - s[2]) * 1.5), lane = (h(i, 1) - .5) * (50 + 70 * Math.sin(w * Math.PI)), [x, y] = at(150 + leg * 306 + 306 * w, 350 - Math.sin(w * Math.PI) * 215 + lane); const flown = (head * 2) % 1, pile = u > head ? (118 + 20 * h(i, 2)) * mix(.16 + .5 * h(i, 4), 1, Math.abs(Math.cos(flown * Math.PI)) ** 3) : 0, a = h(i) * TAU + t * (.5 + 5 * Math.sin(flown * Math.PI) * .2), [cx, cy] = at(150 + 612 * head, 350 - Math.sin(flown * Math.PI) * 215); if (pile) return [cx + Math.cos(a) * pile * 1.118, cy + Math.sin(a) * pile * 1.118, 5, i % 3 ? LIME : INK, clamp(Math.abs(head * 2 - Math.round(head * 2)) < .02 ? 1 : .8) * (1 - late * .3)]; return [x, y, 4 + 4 * h(i, 3), i % 3 ? LIME : i % 2 ? DARK : INK, 1]; }}),
  open: (s) => ({ when: (i) => [h(i) * .3, .8], dot(i, t) { const u = t - s[1] - .5, [x, y] = PANEL(i / N + t * .03), [cx, cy] = at(456, 340); if (u < 0) return [x, y, 5.5, i % 4 ? DARK : INK, 1]; const k = (1 - Math.exp(-u * 1.8)) * h(i, 1); return [x + (x - cx) * k * .5, y + (y - cy) * k * .5 + Math.sin(u + i) * 8, 5.5, i % 4 ? LIME : INK, mix(1, .75, clamp(u))]; }}),
  // Everyone who sent something, and in the middle everyone who uses it.
  // Without motion they are a plain list, from `art.js`.
  names: (s) => ({ listed: true, when: (i) => [h(i) * .4, 1.1], dot(i, t, m) { const y = 1 - (i + .5) / N * 2, r = Math.sqrt(1 - y * y), a = i * 2.39996 + t * .55 + m[0] * .8, z = Math.sin(a) * r, p = 1 / (1 - z * .22); return [ORB[0] + Math.cos(a) * r * 395 * p, ORB[1] + y * 395 * p, (3.2 + z * 1.6) * p, z > 0 ? DARK : GREY, .28 + .4 * (z + 1) / 2]; },
    over(g, t, m) { g.textAlign = "center"; const list = HELPERS.map((name, i) => { const [lat, lon] = NAMES[i], a = lon + t * .55 + m[0] * .8, r = Math.cos(lat); return [name, Math.cos(a) * r, Math.sin(lat), Math.sin(a) * r, i]; }).sort((a, b) => a[3] - b[3]); const pill = out((t - s[1] + .2) * 2.2);
      const chip = (name, x, y, size, a, lime) => { g.save(); g.globalAlpha = a; g.translate(x, y); g.scale(size, size); g.font = '700 32px ' + sans; const w = g.measureText(name).width + 52; g.beginPath(); g.roundRect(-w / 2, -32, w, 64, 32); g.fillStyle = lime ? "#c8f03c" : "#fff"; g.strokeStyle = "#1b1b1e"; g.lineWidth = 4; g.fill(); g.stroke(); g.fillStyle = "#1b1b1e"; g.fillText(name, 0, 11); g.restore(); };
      for (const [name, x, y, z, i] of list) { const k = out((t - .9 - i * .07) * 2), p = 1 / (1 - z * .22); chip(name, ORB[0] + x * 385 * p, ORB[1] + y * 385 * p, k * p * (.82 + z * .16), k * clamp(.62 + z * .75)); } if (pill > 0) chip(L.everyone, ...ORB, 1.75 * pill * (1 + .03 * Math.sin(t * 3)), 1, true); }}),
  capsule: (s, state) => ({ when: (i) => [h(i) * .5, 1.2], dot(i, t) { const fly = state.fly; if (fly !== undefined && t > fly) { const u = t - fly, y = 1190 - 2600 * u * u - h(i, 1) * 900 * Math.min(1, u * 1.6) * -1; return [540 + (h(i) - .5) * 420 * (1 + u), y, 4 + 7 * h(i, 2), i % 3 ? LIME : INK, clamp(1.6 - u * 1.1) * clamp(u * 8)]; } const y = 1900 - ((h(i, 1) * 1900 + t * (30 + 40 * h(i, 2))) % 1900); return [h(i) * 1080 + Math.sin(t * .6 + i) * 20, y, 3 + 5 * h(i, 3), DARK, i % 6 ? 0 : .45]; } }),
  // The year runs out like a limit, comes back full, and is let off.
  year: (s) => ({ night: () => true, from: RING, trail: s[3], dot(i, t) { const u = i / N, a = u * TAU * 3 - Math.PI / 2, order = u * 3 % 1, r = 214 + Math.floor(u * 3) * 14, x = RING[0] + Math.cos(a) * r, y = RING[1] + Math.sin(a) * r, gone = t - .8 - order * 1.3, back = both((t - 2.45 - order * .9) / .8); if (i >= 300 && t > s[3]) { const b = burst(i - 300, t - s[3]); return b; } const lit = t > s[3] ? 7.5 : 6.5; if (gone < 0) return [x, y, 6.5, PAPER, 1]; const fx = x + (h(i) - .5) * 160 * gone, fy = y + 520 * gone * gone; return [mix(fx, x, back), mix(fy, y, back), lit + Math.sin(t * 4 - order * TAU) * 1.2 * back, back > .02 ? LIME : PAPER, back > .02 ? 1 : clamp(1.5 - gone)]; }}),
};

/** The canvas under a sheet, and `top` for what a scene draws `over` the stars: that belongs to its sheet, and comes and goes with it. `now()` is the sheet's own time, which stands still with everything else on it. */
export function dots(canvas, top, { now, night, still }) {
  const g = canvas.getContext("2d"), o = top.getContext("2d"), was = Array.from({ length: N }, () => [540, 900, 3, LIME, 0]), is = was.map((d) => [...d]), mouse = [0, 0], aim = [0, 0];
  let scene = null, floods = [], dark = false, running = 0, text = [1070, 1700];
  function flood(to, origin, t) { if (to === dark) return; floods.push({ to, origin, t }); dark = to; night(to); }
  function paint() {
    const t = now(); mouse[0] += (aim[0] - mouse[0]) * .06; mouse[1] += (aim[1] - mouse[1]) * .06; if (scene.night) flood(scene.night(t), scene.from ?? [540, 560], t); else flood(false, [540, 560], t);
    // The paper turns to night, or back, from one point outwards.
    while (floods.length > 1 && t - floods[1].t > .9) floods.shift(); const paper = (to) => to ? "#1b1b1e" : "#f5f5f1", first = floods[0]; g.fillStyle = first ? paper(floods.length > 1 || t - first.t > .9 || still ? first.to : !first.to) : "#f5f5f1"; g.fillRect(0, 0, 1080, 1920);
    for (const f of floods) { const k = still ? 1 : both((t - f.t) / .9); if (k > 0 && k < 1) { g.fillStyle = paper(f.to); g.beginPath(); g.arc(...f.origin, k * 1650, 0, TAU); g.fill(); } }
    for (let i = 0; i < N; i++) {
      const [x, y, r, c, a] = scene.dot(i, t, mouse), [delay, long] = scene.when?.(i) ?? [h(i) * .25, .8], k = still ? 1 : both((t - delay) / long), d = is[i];
      if (k >= 1) { d[0] = x; d[1] = y; d[2] = r; d[3] = c; d[4] = a; } else { const w = was[i], bend = Math.sin(k * Math.PI) * (h(i, 9) - .5) * .7; d[0] = mix(w[0], x, k) - (y - w[1]) * bend; d[1] = mix(w[1], y, k) + (x - w[0]) * bend; d[2] = mix(w[2], r, k); d[3] = w[3] === c ? c : [0, 1, 2].map((n) => mix(w[3][n], c[n], k)); d[4] = mix(w[4], a, k); }
      let see = d[4]; if (see <= .01 || d[2] <= 0) continue; if (d[1] > text[0] && d[1] < text[1]) see *= mix(1, .3, clamp((d[1] - text[0]) / 60) * clamp((text[1] - d[1]) / 60)); g.globalAlpha = Math.min(1, see); const color = `rgb(${d[3][0] | 0},${d[3][1] | 0},${d[3][2] | 0})`;
      if (t > scene.trail && i >= 300) { const old = scene.dot(i, t - .07, mouse); if (Math.abs(old[1] - y) < 200 && old[4] > .01) { g.setTransform(1, 0, 0, 1, 0, 0); g.strokeStyle = color; g.lineWidth = r * .7; g.lineCap = "round"; g.beginPath(); g.moveTo(old[0], old[1]); g.lineTo(x, y + .1); g.stroke(); } }
      g.fillStyle = color; const z = d[2] * (scene.size ?? 1.6), turn = (h(i, 7) - .5) * 1.2 + Math.sin(t * .9 + i) * .35, c1 = Math.cos(turn) * z, s1 = Math.sin(turn) * z; g.setTransform(c1, s1, -s1, c1, d[0], d[1]); g.fill(STAR);
    }
    g.setTransform(1, 0, 0, 1, 0, 0); g.globalAlpha = 1; o.clearRect(0, 0, 1080, 1920); if (!still || !scene.listed) scene.over?.(o, t, mouse);
  }
  const loop = (run) => { if (run !== running) return; if (scene) paint(); requestAnimationFrame(() => loop(run)); };
  return { paint, point: (x, y) => { aim[0] = x; aim[1] = y; },
    /** `keep` is the words' top and bottom, where the dots stay faint. */
    to(next, keep) { is.forEach((d, i) => { was[i] = [...d]; }); if (floods.length) floods = [{ ...floods.at(-1), t: -9 }]; scene = next; text = keep; },
    /** Nothing half turned to night, for a picture that stands still. */
    settle() { paint(); floods = floods.slice(-1).map((f) => ({ ...f, t: -9 })); paint(); },
    begin() { was.concat(is).forEach((d) => { d[0] = 540 + (Math.random() - .5) * 500; d[1] = 900; d[2] = 3; d[3] = LIME; d[4] = 0; }); scene = null; floods = []; dark = false; night(false); loop(++running); }, end() { running++; } };
}
