// The hidden ending: stay on the last page, and its robot jumps down out of the poster. The landing
// shakes the poster off the wall, and the other 22 come running for a group photo around it.
import { Robot } from "../robots/robots.js";
import { g, INK, LIME, DARK, WHITE, GREY, TAU, W, H, clamp, span, mix, inout, out5, pop, type, fit, put, rect, disc, clip } from "../shared/ink.js";
import { drawn, coat, FIGURES, COLORS } from "./bot.js";
import { T } from "../shared/words.js";
import { year } from "../shared/data.js";
import { dress, act, spot } from "./eggs.js";

/** When things happen, in seconds: the leap, the landing that knocks the poster, its fall, the step coming up, the count, the shutter, the print. */
export const LEAP = .4, LANDS = 1, LOOSE = 1.4, STAR = 7.25, COUNT = 8, SHUTTER = 9.5, PRINT = 10, SETTLED = 11.4;

// ---- Where everybody stands: x, y of the feet, size. From the back row to the front.
const ROWS = [[890, 90, 265, 445, 630, 810, 990], [1085, 175, 355, 545, 730, 905], [1285, 85, 262, 440, 640, 818, 995], [1490, 100, 285, 800, 985]];
const wobble = (n) => { const x = Math.sin(n * 91.7 + 4.1) * 9301.7; return x - Math.floor(x) - .5; };
const PLACES = ROWS.flatMap(([y, ...xs], row) => xs.map((x, col) => ({ x: x + wobble(row * 9 + col) * 26, y: y + wobble(row * 9 + col + .5) * 34, size: 410 + wobble(row * 9 + col + .7) * 46, color: COLORS[(col * 2 + row * 3) % 7] })));
/** They come in no order that anyone could guess, one every quarter of a second. */
const ORDER = [18, 3, 12, 8, 0, 20, 15, 6, 10, 1, 17, 13, 5, 9, 2, 19, 11, 7, 14, 4, 16];
export const ARRIVALS = ORDER.map((place, k) => ({ place, at: 2 + k * .25, x: PLACES[place].x, way: ["left", "drop", "right"][k % 3] }));
/** The last one is late, and is still in the air when the shutter goes. */
const LATE = { x: 842, y: 1700, size: 440 }, FRONT = { x: 540, y: 1580, size: 640 }, GROUND = 1716;

export const canvas = (name, wide) => { const c = Object.assign(document.createElement("canvas"), { className: "bot" }); c.style.setProperty("width", `${wide}px`, "important"); c.style.setProperty("height", `${wide}px`, "important"); document.body.append(c); return c; };
let crowd = null;
/** Keeps the other 22 ready: drawn once while the last page is up, moving only once they are seen. */
export function gather(on) {
  crowd ??= Array.from({ length: 22 }, (_, i) => new Robot(canvas(i, 200), { room: 1.4, moves: false, material: i % 3 === 1 ? "fluffy" : "flat" }));
  const others = FIGURES.filter((name) => name !== drawn.figure);
  crowd.forEach((robot, i) => Object.assign(robot, { figure: others[i * 5 % 22], color: PLACES[ARRIVALS[i]?.place]?.color ?? WHITE, moves: on > 0 && on < PRINT, mood: on > COUNT ? "smiling" : "idle" }));
}

/** A picture on its feet, `lift` above the ground, where its shadow stays. */
const stand = (picture, size, x, y, lift = 0, squash = 0, turn = 0) => {
  const k = 1 / (1 + Math.max(0, lift) / 260); put(x, y, () => { g.fillStyle = "#1b1b1e2e"; g.beginPath(); g.ellipse(0, 0, size * .27 * k, size * .05 * k, 0, 0, TAU); g.fill(); });
  put(x, y - lift, () => { const wide = size * (picture.grow ?? 1); if (picture.width) g.drawImage(picture, -wide / 2, -size * .255 - wide / 2, wide, wide); }, turn, 1 + squash, 1 - squash);
};
/** A white edge, as on a sticker, so that whoever is in the middle stands out, even in lime on lime. */
const edge = document.createElement("canvas"), e = edge.getContext("2d");
function sticker(picture) {
  if (!picture.width) return picture; const w = edge.width = edge.height = picture.width, d = w * .014;
  for (let i = 0; i < 12; i++) e.drawImage(picture, Math.cos(i / 12 * TAU) * d, Math.sin(i / 12 * TAU) * d);
  e.globalCompositeOperation = "source-in"; e.fillStyle = WHITE; e.fillRect(0, 0, w, w); e.globalCompositeOperation = "source-over"; e.drawImage(picture, 0, 0); edge.grow = picture.grow ?? 1;
  return edge;
}
/** The landing gives a little, and until the count they bob on the beat. */
const land = (t, at) => t < at ? 0 : Math.exp(-7 * (t - at)) * Math.cos((t - at) * 24) * .22;
const bob = (t, at, k) => t < at + .5 || t > COUNT ? 0 : Math.abs(Math.sin((t + k % 2 * .25) * TAU)) * 13;
function enter({ way, at }, place, picture, t, k) {
  const long = way === "drop" ? .5 : .75, p = clamp((t - at + long) / long); if (!p) return;
  if (way === "drop") { stand(picture, place.size, place.x, place.y, 1600 * (1 - p * p) + bob(t, at, k), land(t, at)); return; }
  const from = way === "left" ? -200 : W + 200, hop = p < 1 ? Math.abs(Math.sin(p * Math.PI * 3)) * 90 : 0;
  stand(picture, place.size, mix(from, place.x, p), place.y, hop + bob(t, at, k), land(t, at), p < 1 ? (way === "left" ? .12 : -.12) : 0);
}

const lines = (list, t, at, off) => list.forEach((s, i) => { const p = out5(span(t, at + i * .12, at + i * .12 + .4)) * (1 - out5(span(t, off, off + .25))); if (p) clip(() => g.rect(0, 150 + i * 132, W, 140), () => fit(s, 84, 262 + i * 132 + 150 * (1 - p), 116, 912, INK, "left", 900)); });
/** The wall behind the poster, with everyone who has come so far. */
function scene(t, dots, hero) {
  rect(0, 0, W, H, LIME); dots(0, 0, W, 780, 40, (x, y) => clamp(.5 - y / 1500) * .55, DARK); rect(0, 790, W, H - 790, "#b6de2f"); rect(0, 790, W, 8, DARK);
  lines(T.photo.wait, t, LOOSE + .3, COUNT - .3);
  const by = ARRIVALS.map((a, k) => ({ ...a, k })).sort((a, b) => a.place - b.place);
  for (const a of by) enter(a, PLACES[a.place], crowd[a.k].canvas, t, a.k);
  hero(t);
  const run = span(t, SHUTTER - .75, SHUTTER + .15); if (run) stand(crowd[21].canvas, LATE.size, mix(W + 260, LATE.x - 40, run), LATE.y, Math.abs(Math.sin(run * Math.PI * 2.55)) * 130, 0, -.28);
  for (let n = 0; n < 3; n++) { const at = COUNT + n * .5, k = pop(t, at, .3); if (k && t < at + .5) put(540, 330, () => { disc(0, 0, 150, INK); type(String(3 - n), 0, 78, 220, LIME, "center", 900, 0); }, 0, k); }
}

/** Whoever this showing drew: out of the poster in one leap, at the front from then on, and lifted by a step in the end. `q` runs on from the page. */
function lead(t, bot, q) {
  if (t < LEAP) return;
  const picture = sticker(dress(bot, q)), u = (t - LEAP) / (LANDS - LEAP);
  if (u < 1) { const [down, size] = spot(), from = 520 + down + size * .255, y = from - 620 * u + (GROUND - from + 620) * u * u; stand(picture, mix(size, FRONT.size, u), 540, GROUND, GROUND - y, -.12 * Math.sin(u * Math.PI), Math.sin(u * TAU) * .16); return; }
  const up = pop(t, STAR - .2, .35), feet = mix(GROUND, FRONT.y, up);
  if (up) clip(() => g.rect(0, 0, W, GROUND), () => { rect(345, feet - 8, 390, 180, INK, 18); fit(T.photo.centre, 540, feet + 112, 62, 340, LIME, "center", 900, 0); });
  stand(picture, FRONT.size, 540, feet, t < STAR ? bob(t, LANDS, 0) : 0, land(t, LANDS) * 1.3 + land(t, STAR) * .7);
}

// ---- The poster, as it was a moment ago, and the photo, as the shutter caught it.
const copy = () => Object.assign(document.createElement("canvas"), { width: W, height: H }).getContext("2d");
let poster, photo, hung = false, taken = false;
const keep = (to) => to.drawImage(g.canvas, 0, 0);
/** `under` draws the last page as it goes on; `q` is the clock of its robot; `dots` is the posters' halftone. */
export function finale(t, { bot, dots, under, q }) {
  poster ??= copy(); photo ??= copy();
  const page = (gone, squat = 0) => { Object.assign(act, { gone, squat }); g.save(); under(); g.restore(); Object.assign(act, { gone: false, squat: 0 }); }, hero = (at) => lead(at, bot, q);
  if (t < SHUTTER) taken = false;
  // It crouches on the poster, which carries on around it, and is gone from it in the same moment that it jumps.
  if (t < LANDS) { hung = false; page(t >= LEAP, inout(span(t, .08, LEAP)) * .2); hero(t); return; }
  if (t < LOOSE + .8 && !hung) { page(true); keep(poster); hung = true; }
  if (t < PRINT) {
    scene(Math.min(t, SHUTTER), dots, (at) => {
      // The nail at the top left holds a moment longer than the other.
      if (t < LOOSE + .8) { const k = t - LANDS, swing = .16 * (1 - Math.exp(-5 * k) * Math.cos(k * 16)), a = Math.max(0, t - LOOSE); put(90 + a * 60, 90 + 2900 * a * a, () => { g.shadowColor = "#0007"; g.shadowBlur = 60; g.drawImage(poster.canvas, -90, -90); }, swing + a * .5); }
      hero(at);
    });
    if (t >= SHUTTER && !taken) { keep(photo); taken = crowd.every((r) => r.drawn); }
  } else {
    if (!taken) { scene(SHUTTER, dots, hero); keep(photo); taken = crowd.every((r) => r.drawn); }
    print(t);
  }
  const flash = t < SHUTTER ? 0 : 1 - span(t, SHUTTER + .08, PRINT + .35); if (flash) { g.globalAlpha = flash; rect(0, 0, W, H, WHITE); g.globalAlpha = 1; }
}
/** The photo, printed, on a dark table. */
function print(t) {
  rect(0, 0, W, H, INK);
  const p = out5(span(t, PRINT, PRINT + .6)), whose = T.drawn(T.eggs[drawn.egg]?.name, T.robots[drawn.figure]);
  put(540, 990, () => {
    g.save(); g.shadowColor = "#000a"; g.shadowBlur = 70; g.shadowOffsetY = 26; rect(-440, -560, 880, 1120, "#fbfbf8", 10); g.restore();
    clip(() => g.rect(-400, -520, 800, 844), () => g.drawImage(photo.canvas, 0, 600, W, 1139, -400, -520, 800, 844));
    g.globalAlpha = span(t, PRINT + .5, PRINT + .8); fit(T.photo.title(year), -396, 418, 64, 792, INK, "left", 900); fit(T.photo.whose(whose), -396, 492, 38, 792, GREY, "left", 700, 0); g.globalAlpha = 1;
  }, mix(-.16, -.035, p), mix(1.35, 1, p));
  const k = out5(span(t, PRINT + .7, PRINT + 1.1)); if (k) { g.globalAlpha = k; fit(T.photo.found, 540, 250, 116, 912, LIME, "center", 900); fit(T.photo.hidden, 540, 330, 40, 912, WHITE, "center", 700, 0); g.globalAlpha = 1; }
}
