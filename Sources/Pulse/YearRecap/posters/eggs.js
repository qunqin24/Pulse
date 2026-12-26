// The robot's stage on the last page, and what an egg does to it: 像素, 萤火, 鎏金, 彩虹, from common to rare.
import { g, INK, LIME, DARK, PALE, WHITE, GREY, TAU, W, H, clamp, span, inout, pop, type, fit, put, rect, disc, clip, poly } from "../shared/ink.js";
import { drawn, pokes, EGGS, TURN, TURNS, FALL, now, once } from "./bot.js";
import { T } from "../shared/words.js";

const RAINBOW = ["#ff4d4d", "#ff9a2e", "#ffd83d", "#4fd66b", "#35b6ff", "#7a5cff", "#ff6fb5"];
const GOLD = ["#fff1b0", "#ffd34d", "#d9971a", "#fff7d1", "#f2b632", "#b97a10"];
const chance = (n) => { const x = Math.sin(n * 127.1 + 11.7) * 43758.5453; return x - Math.floor(x); };
const since = () => pokes.length ? (performance.now() - pokes.at(-1).now) / 1000 : 9;

// ---- Costumes: the renderer's frame, repainted.
const sheet = document.createElement("canvas"), s = sheet.getContext("2d");
/** Lays colour over the robot's own shading, inside its outline. `shine` goes on top as light. */
function dye(canvas, colour, shine) {
  const w = sheet.width = canvas.width, h = sheet.height = canvas.height;
  s.drawImage(canvas, 0, 0);
  s.globalCompositeOperation = "multiply"; s.fillStyle = colour(w, h); s.fillRect(0, 0, w, h);
  if (shine) { s.globalCompositeOperation = "screen"; s.fillStyle = shine(w, h); s.fillRect(0, 0, w, h); }
  s.globalCompositeOperation = "destination-in"; s.drawImage(canvas, 0, 0);
  s.globalCompositeOperation = "source-over";
  return sheet;
}
/** Bands of colour running down to the right, `slide` of the way along. */
const bands = (colours, slide) => (w, h) => {
  const paint = s.createLinearGradient(w * (.1 - slide), h * (.1 - slide), w * (1.7 - slide), h * (1.7 - slide)), n = colours.length * 2;
  for (let i = 0; i <= n; i++) paint.addColorStop(i / n, colours[i % colours.length]);
  return paint;
};
const glint = (p) => (w, h) => {
  const x = (p * 2.4 - .7) * w, paint = s.createLinearGradient(x, 0, x + w * .3, h * .3);
  paint.addColorStop(0, "#0000"); paint.addColorStop(.5, "#fffbe6d0"); paint.addColorStop(1, "#0000");
  return paint;
};

const CELLS = 46, tiny = Object.assign(document.createElement("canvas"), { width: CELLS, height: CELLS }), p = tiny.getContext("2d", { willReadFrequently: true });
let beat = -1;
/** Ten frames a second on a coarse grid, with a dark outline, as an old console drew it. */
function pixels(canvas) {
  const now = Math.floor(performance.now() / 100); if (now === beat) return tiny; beat = now;
  p.imageSmoothingQuality = "high"; p.clearRect(0, 0, CELLS, CELLS); p.drawImage(canvas, 0, 0, CELLS, CELLS);
  const image = p.getImageData(0, 0, CELLS, CELLS), d = image.data, solid = Array.from({ length: CELLS * CELLS }, (_, i) => d[i * 4 + 3] > 110);
  for (let i = 0; i < CELLS * CELLS; i++) {
    const x = i % CELLS, edge = !solid[i] && (x && solid[i - 1] || x < CELLS - 1 && solid[i + 1] || solid[i - CELLS] || solid[i + CELLS]), at = i * 4;
    if (solid[i]) { const dark = d[at] + d[at + 1] + d[at + 2] < 210; for (let k = 0; k < 3; k++) d[at + k] = dark ? 27 : Math.round(d[at + k] / 36) * 36; d[at + 3] = 255; }
    else { d[at] = d[at + 1] = 27; d[at + 2] = 30; d[at + 3] = edge ? 255 : 0; }
  }
  p.putImageData(image, 0, 0);
  return tiny;
}

const costume = { pixel: pixels, gold: (c, q) => dye(c, bands(GOLD, .12 + Math.sin(q * .5) * .1), glint(q / 2.6 % 1)), rainbow: (c, q) => dye(c, bands(RAINBOW, q * .12 % 1)), faded: (c, q) => edged(c, q) };
/** The robot as it would have been without an egg, and all the way around it what is left of the rainbow, still running, with a dark line to hold it. `grow`: how much larger than the frame, so that the edge is not cut off. */
const hem = document.createElement("canvas"), h = hem.getContext("2d");
function edged(canvas, q) {
  const wide = canvas.width, high = canvas.height, pad = Math.ceil(wide * .04), ring = (colour) => { s.globalCompositeOperation = "source-in"; s.fillStyle = colour; s.fillRect(0, 0, wide, high); s.globalCompositeOperation = "source-over"; };
  const around = s.createConicGradient(q * .9, wide / 2, high * .52); for (let i = 0; i <= 7; i++) around.addColorStop(i / 7, RAINBOW[i % 7]);
  hem.width = wide + pad * 2; hem.height = high + pad * 2; h.translate(pad, pad);
  for (const [far, colour] of [[.031, INK], [.024, around]]) { const line = dye(canvas, () => "#fff"); ring(colour); for (let i = 0; i < 24; i++) h.drawImage(line, Math.cos(i / 24 * TAU) * far * wide, Math.sin(i / 24 * TAU) * far * wide); }
  h.drawImage(canvas, 0, 0); hem.grow = hem.width / wide;
  return hem;
}
/** The renderer's frame in the costume of the egg, if there is one. */
export const dress = (canvas, q) => { if (!canvas.width) return canvas; const picture = costume[drawn.egg]?.(canvas, q) ?? canvas, k = white(); return k ? bleach(picture, k) : picture; };
/** About to turn, the robot goes white, and comes out of the white as something else. The rainbow's disc is white too, so there it is quicker. Losing its colours, it goes grey. */
const white = () => { const { egg, ago, next, left } = now(); return next ? span(-left, -.8, -.1) : ago === null || egg === "faded" ? 0 : 1 - (egg === "rainbow" ? span(ago, 0, .3) : span(ago, .1, .55)); };
const blank = document.createElement("canvas"), w = blank.getContext("2d");
function bleach(picture, k) {
  blank.width = picture.width; blank.height = picture.height; w.drawImage(picture, 0, 0);
  blank.grow = picture.grow ?? 1; w.globalCompositeOperation = "source-atop"; w.globalAlpha = k; w.fillStyle = now().next === "faded" ? "#a9a9a2" : "#fffdf2"; w.fillRect(0, 0, blank.width, blank.height);
  return blank;
}
/** The hidden ending has the robot crouch, then leave the poster. */
export const act = { squat: 0, gone: false };
/** Where the robot stands on the poster: how far below the disc's centre, and how wide. */
export const spot = () => drawn.egg ? [-92, 700] : [20, 740];
/** The robot, `size` wide around the origin, squashed by a tap. */
function robot(canvas, size, q) {
  if (!canvas.width) return;
  const picture = dress(canvas, q), ago = since(), squash = Math.exp(-6 * ago) * Math.cos(ago * 22) * .2 + act.squat;
  // It stands on its feet, so the squash is measured from there.
  put(0, size * .36, () => { g.save(); g.imageSmoothingEnabled = drawn.egg !== "pixel"; const { grow = 1 } = picture, wide = size * grow; g.drawImage(picture, -wide / 2, -size * .36 - wide / 2, wide, wide); g.restore(); }, 0, 1 + squash, 1 - squash);
}

// ---- The stage: a disc of 440 with rings going out from it, around the origin.
const round = () => g.arc(0, 0, 440, 0, TAU);
const rings = (q, colour, dash) => {
  for (let k = 1; k < 5; k++) { g.lineWidth = dash ? 24 : 14; if (dash) g.setLineDash([24, 24]); g.strokeStyle = colour(k + Math.floor(q * 30 / 46) * 6); g.globalAlpha = .7 - k * .15; g.beginPath(); g.arc(0, 0, 440 + k * 46 + (q * 30) % 46, 0, TAU); g.stroke(); }
  g.setLineDash([]); g.globalAlpha = 1;
};
const star = (x, y, r, fill) => poly(Array.from({ length: 8 }, (_, i) => { const a = i / 8 * TAU, l = i % 2 ? r * .28 : r; return [x + Math.cos(a) * l, y + Math.sin(a) * l]; }), fill);
const twinkle = (q, n, colour, size) => { for (let i = 0; i < n; i++) { const a = chance(i + 40) * TAU, r = 200 + chance(i + 41.3) * 225, k = Math.max(0, Math.sin(q * (1.1 + chance(i + 42)) + i * 1.7)) ** 3; if (k > .02) star(Math.cos(a) * r, Math.sin(a) * r, size * (.5 + chance(i + 43)) * k, colour); } };

const scenes = {
  pixel(q, theme) {
    const cell = 40, fill = theme === 1 ? WHITE : LIME;
    rings(q, () => theme === 1 ? WHITE : theme ? DARK : LIME, true);
    for (let j = -11; j < 11; j++) { const y = (j + .5) * cell, half = Math.round(Math.sqrt(440 ** 2 - y ** 2) / cell) * cell; rect(-half, j * cell, half * 2, cell + 1, fill); for (let i = -half / cell; i < half / cell; i++) if ((i + j) % 2 && chance(i * 31 + j) < clamp((i + j) / 22 + .35) * .8) rect(i * cell, j * cell, cell, cell, theme === 1 ? PALE : DARK); }
  },
  glow(q) {
    const on = inout(span(q, .5, 1.3)), pulse = on * (.86 + .14 * Math.sin(q * 2.2)) + Math.exp(-3 * since()) * .5;
    disc(0, 0, 440, "#0d1108"); g.globalAlpha = 1; rings(q, () => LIME);
    clip(round, () => {
      const light = g.createRadialGradient(0, -20, 60, 0, -20, 430); light.addColorStop(0, "#c8f03cee"); light.addColorStop(.5, "#c8f03c88"); light.addColorStop(1, "#c8f03c22");
      g.globalAlpha = Math.min(1, pulse); g.fillStyle = light; g.fillRect(-440, -440, 880, 880); g.globalAlpha = 1; twinkle(q, 16, PALE, 26);
      // Fireflies wander up through the dark.
      for (let i = 0; i < 26; i++) { const life = (q * (.07 + chance(i) * .06) + chance(i + 5)) % 1, x = (chance(i + 9) - .5) * 800 + Math.sin(q * .9 + i) * 46, y = 440 - life * 880, k = on * Math.sin(life * Math.PI) * (.55 + .45 * Math.sin(q * 3 + i * 2)); if (k <= 0) continue; g.globalAlpha = k * .28; disc(x, y, 24, LIME); g.globalAlpha = k; disc(x, y, 7, "#f4ffd0"); }
      g.globalAlpha = 1;
    });
  },
  gold(q) {
    disc(0, 0, 440, "#2b2413"); rings(q, (k) => GOLD[k % 2 ? 1 : 4]);
    clip(round, () => { for (let i = 0; i < 14; i++) { const a = i / 14 * TAU + q * .14; poly([[0, 0], [Math.cos(a) * 460, Math.sin(a) * 460], [Math.cos(a + .22) * 460, Math.sin(a + .22) * 460]], "#ffd34d38"); } twinkle(q, 22, "#fff1b0", 44); });
  },
};
/** Everything behind the title: disc, rings and robot. `dots` is the posters' halftone. */
export function stage(bot, q, theme, dots) {
  // Turning, it shakes harder and harder, then jumps out at the reader; one that loses its colours sinks instead.
  const { egg, ago, next, left } = now(), a = ago ?? 9, shake = next ? span(-left, -.9, 0) ** 2 : 0, fell = egg === "faded", leap = a < 2 ? (fell ? -.16 : .3) * Math.exp(-6 * a) : 0;
  if (scenes[drawn.egg]) scenes[drawn.egg](q, theme);
  else {
    const rainbow = drawn.egg === "rainbow", bright = theme === 1 || rainbow;
    disc(0, 0, 440, bright ? WHITE : LIME); rings(q, (k) => rainbow ? RAINBOW[k % 7] : theme === 1 ? WHITE : theme ? DARK : LIME);
    clip(round, () => dots(-440, -440, 880, 880, 34, (x, y) => clamp((x + y) / 900 + .45) * .8, bright ? PALE : DARK));
  }
  // An egg's robot stands higher, clear of its card.
  const [down, size] = spot(); if (!act.gone) put(Math.sin(q * 71) * 16 * shake, down, () => robot(bot, size, q), Math.sin(q * 53) * .05 * shake, 1 + (fell ? -leap : leap), 1 + leap);
  // The light it turns in: a ring that runs out over the page.
  if (!fell && a < .7) { const p = 1 - (1 - a / .7) ** 3; g.globalAlpha = 1 - a / .7; g.lineWidth = 70 * (1 - p) + 6; g.strokeStyle = "#fffdf2"; g.beginPath(); g.arc(0, 0, 200 + p * 900, 0, TAU); g.stroke(); g.globalAlpha = 1; }
  if (fell && a < 1.1) puff(a);
}
/** A cloud of grey where the colours were. */
function puff(a) {
  for (let i = 0; i < 16; i++) { const way = i / 16 * TAU + chance(i + 240), far = (1 - Math.exp(-4 * a)) * (150 + chance(i + 250) * 190), p = a / 1.1; g.globalAlpha = (1 - p) ** 1.5; disc(Math.cos(way) * far, -60 + Math.sin(way) * far * .8 - 90 * p, (60 + chance(i + 260) * 60) * (.5 + p * .7), i % 2 ? "#d9d9d2" : "#b9b9b1"); }
  g.globalAlpha = 1;
}

// ---- What each egg sets off over the whole page. No two alike, and the rarer the grander: confetti is the rainbow's alone.
/** 像素: blocks spring out of the robot, bounce on the card, or on the title beside it, and blink out. */
const G = 3000, BLOCKS = ["#ffd83d", "#35b6ff", "#ff6fb5", WHITE, LIME];
const burst = (at, n, count) => Array.from({ length: count }, (_, i) => { const k = n * 100 + i; return { at: at + chance(k) * .12, x: 540 + (chance(k + .1) - .5) * 200, vx: (chance(k + .2) - .5) * 1100, vy: -(700 + chance(k + .3) * 900), size: chance(k + .4) > .6 ? 60 : 40, color: BLOCKS[k % 5] }; });
const FIRST = burst(3.7, 0, 34), grid = (v) => Math.round(v / 20) * 20;
function hop(b, a) {
  let y = 430, v = b.vy, left = a, moved = 0; const beside = Math.abs(b.vx) > 420, floor = (beside ? 858 : 604) - b.size / 2;
  for (let i = 0; i < 4; i++) {
    const land = (-v + Math.sqrt(v * v + 2 * G * (floor - y))) / G;
    if (left < land) return [b.x + b.vx * (moved + left), y + v * left + G * left * left / 2, 0];
    left -= land; moved += land; v = -(v + G * land) * .42; y = floor;
  }
  return [b.x + b.vx * moved, floor, left];
}
function blocks(t) {
  for (const b of [...FIRST, ...pokes.slice(-4).flatMap((x) => burst(x.t, 1 + pokes.indexOf(x) % 7, 14))]) {
    const a = Math.floor((t - b.at) * 20) / 20; if (a <= 0) continue;
    const [x, y, still] = hop(b, a); if (still > .9 || still > .4 && Math.floor(still * 10) % 2) continue;
    const l = grid(x) - b.size / 2, top = grid(y) - b.size / 2; rect(l - 6, top - 6, b.size + 12, b.size + 12, INK); rect(l, top, b.size, b.size, b.color);
  }
}

/** 萤火: the lights go out on the whole page but the robot, fireflies cross it, and the lights come back. */
const LOW = Math.asin(310 / 440); // Where the title cuts the disc off, at y = 830.
function night(t, left = 1) {
  const dark = inout(span(t, 3.6, 4.2)) * (1 - inout(span(t, 7, 8.2))) * left; if (!dark) return;
  g.save(); g.beginPath(); g.rect(0, 0, W, H); g.moveTo(540 + 440 * Math.cos(LOW), 830); g.arc(540, 520, 440, LOW, Math.PI - LOW, true); g.closePath(); g.fillStyle = "#05070299"; g.globalAlpha = dark; g.fill("evenodd"); g.fill("evenodd");
  const spill = g.createRadialGradient(540, 520, 420, 540, 520, 1150); spill.addColorStop(0, "#c8f03c1c"); spill.addColorStop(1, "#c8f03c00"); g.fillStyle = spill; g.fill("evenodd"); g.restore();
  for (let i = 0; i < 54; i++) {
    const life = (t * (.05 + chance(i + 60) * .06) + chance(i + 61)) % 1, x = chance(i + 62) * W + Math.sin(t * .8 + i) * 70, y = H + 40 - life * (H + 80), k = dark * Math.sin(life * Math.PI) * (.5 + .5 * Math.sin(t * 2.6 + i * 2)), size = .7 + chance(i + 63) * .8;
    if (k < .02) continue; g.globalAlpha = k * .16; disc(x, y, 40 * size, LIME); g.globalAlpha = k * .3; disc(x, y, 20 * size, LIME); g.globalAlpha = k; disc(x, y, 7 * size, "#f4ffd0");
  }
  g.globalAlpha = 1;
}

/** 鎏金: gold leaf sinks slowly from above for as long as the page is open, and one sheet of light crosses it. */
function leaf(i, a, x, y) {
  const flip = Math.cos(a * (1.1 + chance(i + 80) * 1.2) + i), r = 15 + chance(i + 81) * 22, n = 6;
  put(x, y, () => poly(Array.from({ length: n }, (_, k) => { const w = k / n * TAU, l = r * (.65 + chance(i * 7 + k) * .6); return [Math.cos(w) * l, Math.sin(w) * l]; }), flip > .75 ? "#fff7d1" : flip > 0 ? "#ffd34d" : flip > -.6 ? "#d9971a" : "#b97a10"), a * .5 + i, 1, Math.abs(flip) * .9 + .1);
}
function gilding(t, now) {
  const fade = (y) => 1 - span(y, 880, 1120);
  for (let i = 0; i < 44; i++) {
    const a = t - 3.7 - chance(i + 70) * 3.2; if (a <= 0) continue;
    const long = 7 + chance(i + 71) * 5, b = a % long, y = -60 + b / long * 1240; g.globalAlpha = fade(y);
    if (g.globalAlpha) leaf(i, a, chance(i + 72 + Math.floor(a / long)) * W + Math.sin(b * 1.3 + i) * 60, y);
  }
  // A tap shakes some loose around the robot.
  for (const x of pokes.slice(-4)) for (let i = 0; i < 16; i++) { const a = now - x.t, n = i + pokes.indexOf(x) * 16, way = chance(n + 90) * TAU, far = (1 - Math.exp(-3 * a)) * (180 + chance(n + 91) * 260), y = 430 + Math.sin(way) * far + 70 * a * a; if (a <= 0 || a > 4) continue; g.globalAlpha = fade(y) * (1 - span(a, 2.6, 4)); if (g.globalAlpha) leaf(n, a * 1.6, 540 + Math.cos(way) * far, y); }
  g.globalAlpha = 1;
  const p = span(t, 4.5, 5.7); if (p <= 0 || p >= 1) return;
  const x = -700 + inout(p) * 2500, light = g.createLinearGradient(x, 0, x + 420, 170); light.addColorStop(0, "#ffd34d00"); light.addColorStop(.5, "#fff1b0b0"); light.addColorStop(1, "#ffd34d00");
  g.save(); g.globalCompositeOperation = "screen"; g.fillStyle = light; g.fillRect(0, 0, W, H); g.restore();
}

/** 彩虹: poppers from both sides, three times, thrown hard, stopped by the air, then drifting down. */
const DRAG = 1.5, SINK = 330;
const shoot = (at, volley, count = 46) => [-1, 1].flatMap((side) => Array.from({ length: count }, (_, i) => {
  const k = volley * 1000 + (side + 1) * 200 + i, angle = -Math.PI / 2 + side * -(.12 + chance(k) * .62), speed = 1500 + chance(k + .1) * 2100;
  return { at: at + chance(k + .2) * .06, x: 540 + side * 570, y: 1240, vx: Math.cos(angle) * speed, vy: Math.sin(angle) * speed, fall: SINK * (.7 + chance(k + .3) * .7),
    size: 16 + chance(k + .4) * 20, spin: 3 + chance(k + .5) * 7, sway: 14 + chance(k + .6) * 30, phase: chance(k + .7) * TAU, color: RAINBOW[k % 7], shape: i < count / 9 ? "ribbon" : i % 3 ? "slip" : "dot" };
}));
const PAPERS = EGGS.rainbow.at.flatMap((at, volley) => shoot(at, volley));
const place = (b, a) => { const e = (1 - Math.exp(-DRAG * a)) / DRAG; return [b.x + b.vx * e + Math.sin(a * 2.4 + b.phase) * b.sway * clamp(a), b.y + b.fall * a + (b.vy - b.fall) * e]; };
function poppers(t, now, left = 1) {
  // Each tap fires another, smaller volley; the last three are kept in the air.
  for (const b of [...PAPERS, ...pokes.slice(-3).flatMap((x) => shoot(x.t + t - now, 3 + pokes.indexOf(x) % 5, 20))]) {
    const a = t - b.at; if (a <= 0 || a > 9) continue;
    const [x, y] = place(b, a); if (y > H + 60 && a > 1) continue;
    // It clears away above the figures, so that they can be read.
    g.globalAlpha = (1 - span(a, 4.5, 6.5)) * (1 - span(y, 1080, 1420) * span(a, .6, 1.2)) * left; if (!g.globalAlpha) continue;
    if (b.shape === "ribbon") {
      g.beginPath(); g.lineWidth = 13; g.lineCap = g.lineJoin = "round"; g.strokeStyle = b.color;
      for (let i = 0; i < 22; i++) { const c = a - i * .022 * (1 + clamp(a) * 1.4); if (c < 0) break; const [u, v] = place(b, c), curl = Math.sin(i * .75 + a * 5 + b.phase) * 20 * clamp(a * 2); g.lineTo(u + curl, v); }
      g.stroke();
    } else if (b.shape === "dot") disc(x, y, b.size * .45, b.color);
    else put(x, y, () => rect(-b.size * .5, -b.size * .85, b.size, b.size * 1.7, b.color, 3), a * b.spin * .5 + b.phase, 1, Math.cos(a * b.spin + b.phase));
  }
  g.globalAlpha = 1;
}

const SHOW = { glow: night, gold: gilding, rainbow: poppers };
/** The egg's own show and its card. Nothing at all without one. */
export function salute(t) {
  if (!drawn.egg) return;
  const { egg, from, ago, next, left } = now(), k = from ? pop(ago, egg === "faded" ? .75 : .22, .5) : pop(t, 4, .5);
  // What it was before goes out behind it. What it is now starts its own show from the top.
  if (from && ago < .5) { if (from === "glow") night(t, 1 - ago / .5); if (from === "rainbow") poppers(drawn.turns.length > 1 ? t - TURN[0] + 3.7 : t, t, 1 - ago / .5); }
  const show = () => SHOW[egg]?.(from ? ago + 3.7 : t, t);
  if (egg !== "pixel") show();
  if (from) egg === "faded" ? drop(ago) : shatter(ago);
  // About to change, the card shakes.
  const shake = next ? span(-left, -.9, 0) ** 2 : 0;
  if (k) put(540 + Math.sin(t * 67) * 12 * shake, 730 + Math.sin(t * 83) * 7 * shake, () => { card(egg, from); if (next && next !== "faded") cracks(span(-left, -.75, -.05), next); }, -.03 + Math.sin(t * 59) * .02 * shake, k);
  if (egg === "pixel") blocks(t);
}

// ---- The card of an egg that turns: it cracks from one point outwards, and flies apart in six.
const HEART = [70, -8], EDGE = [[-464, -30], [-190, -133], [200, -133], [464, 20], [250, 133], [-150, 133]], CORNER = { 0: [-464, -133], 2: [464, -133], 3: [464, 133], 5: [-464, 133] };
const BEND = EDGE.map(([x, y], i) => [HEART[0] + (x - HEART[0]) * .5 + (chance(i + 200) - .5) * 60, HEART[1] + (y - HEART[1]) * .5 + (chance(i + 210) - .5) * 50]);
function cracks(p, next) {
  const light = next === "rainbow" ? RAINBOW : GOLD;
  clip(() => g.roundRect(-464, -133, 928, 266, 44), () => {
    g.lineJoin = g.lineCap = "round";
    for (const wide of [20, 9]) EDGE.forEach((end, i) => {
      const far = clamp(p * 1.35 - chance(i + 220) * .35), to = (a, b, k) => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]; if (!far) return;
      g.beginPath(); g.moveTo(...HEART); g.lineTo(...to(HEART, BEND[i], Math.min(1, far * 2))); if (far > .5) g.lineTo(...to(BEND[i], end, far * 2 - 1));
      g.lineWidth = wide; g.strokeStyle = wide === 20 ? INK : light[i % light.length]; g.stroke();
    });
  });
}
function shatter(a) {
  if (a > .9) return;
  EDGE.forEach((from, i) => {
    const j = (i + 1) % 6, to = EDGE[j], x = (from[0] + to[0]) / 2 - HEART[0], y = (from[1] + to[1]) / 2 - HEART[1], far = (1 - Math.exp(-4 * a)) * 1.5;
    g.globalAlpha = 1 - span(a, .45, .9);
    put(540 + x * far, 730 + y * far * 1.6 - 260 * a + 1300 * a * a, () => clip(() => { [HEART, BEND[i], from, ...(CORNER[i] ? [CORNER[i]] : []), to, BEND[j]].forEach(([u, v], n) => n ? g.lineTo(u, v) : g.moveTo(u, v)); g.closePath(); }, () => card(now().from)), -.03 + (chance(i + 230) - .5) * 5 * a);
  });
  g.globalAlpha = 1;
}

/** The rainbow's card comes off its left nail, swings, and drops off the page. */
function drop(a) {
  if (a > 1.3) return; const swing = a < .55 ? .34 * (1 - Math.cos(a / .55 * Math.PI) * 1) : .68 + (a - .55) * .8, y = a < .55 ? 0 : 3400 * (a - .55) ** 2;
  put(960, 610 + y, () => put(-420, 120, () => card("rainbow", drawn.turns.length > 1 ? drawn.first : null)), -.03 - swing);
}

const FOIL = { faded: ["#d9d9d2", "#b9b9b1"], pixel: [LIME, LIME], glow: ["#0d1108", "#26300f"], gold: ["#fff1b0", "#ffd34d", "#d9971a", "#ffe58a"], rainbow: RAINBOW };
/** A few words to whoever drew it, and how rare it is. Both chances are the real ones: the large one is of this egg, or of `from` turning into it, the line's of this egg on this robot. */
function card(key, from) {
  const fell = key === "faded", odds = fell ? FALL : from ? TURNS[from]?.[key] ?? 0 : EGGS[key].odds, { tier, name, drew, words } = T.eggs[key], ink = key === "glow" ? LIME : INK;
  rect(-464, -133, 928, 266, INK, 44); rect(-456, -125, 912, 250, WHITE, 36);
  clip(() => g.roundRect(-456, -125, 912, 250, 36), () => {
    const foil = FOIL[key], paint = g.createLinearGradient(190, -125, 456, 125); foil.forEach((c, i) => paint.addColorStop(i / (foil.length - 1), c));
    rect(200, -125, 256, 250, paint);
    if (key === "pixel") for (let i = 0; i < 7; i++) for (let j = 0; j < 8; j++) if ((i + j) % 2 && chance(i * 7 + j) < .5) rect(200 + i * 40, -125 + j * 40, 40, 40, "#b6de2f");
  });
  fit(from && !fell ? T.turned(T.eggs[from].name, name) : drew, -414, -78, 31, 590, GREY, "left", 700, 0);
  words.forEach((line, i) => fit(line, -416, -6 + i * 68, 60, 592, INK, "left", 900, 0));
  fit(T.once(name, T.robots[drawn.figure], once(key)), -414, 108, 25, 590, GREY, "left", 600, 0);
  fit(tier, 328, -52, 32, 228, ink, "center", 800, 0); type(`${+(odds * 100).toFixed(2)}%`, 328, 44, 100, ink, "center", 900, -.04); fit(fell ? T.falling : from ? T.turning(T.eggs[from].name) : T.odds(name), 328, 90, 28, 228, ink, "center", 700, 0);
}
