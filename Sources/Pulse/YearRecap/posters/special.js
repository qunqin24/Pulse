// The page that is only for this reader: one of four, or none. you.js says which, and with what facts.
// It goes in before the last poster, on its own clock, and brings its own robot, so that the one drawn by lot stays a surprise.
import { Robot } from "../robots/robots.js";
import * as D from "../shared/data.js";
import { g, INK, LIME, DARK, PALE, PAPER, WHITE, GREY, TAU, W, H, clamp, span, mix, out, out5, inout, pop, ring, type, fit, put, rect, disc, poly, clip, stretch, width, facts } from "../shared/ink.js";
import { posters, masks, LEAD, dots, shout } from "./posters.js";
import { canvas } from "./finale.js";
import { logo } from "./logos.js";
import { T, big } from "../shared/words.js";
import { you } from "./you.js";

const NIGHT = "#2a2a2e", DIM = "#4a4a50", SOFT = "#b8b8b0";
const chance = (n) => { const x = Math.sin(n * 91.3 + 7.7) * 9187.3; return x - Math.floor(x); };
const actor = (figure) => new Robot(canvas("guest", 440), { figure, color: WHITE, room: 1.4, moves: false });
/** The robot by its feet. `on` draws on it, in hundredths of its own size from the middle of its feet, upwards negative. */
const stand = (robot, x, y, size, { turn = 0, squash = 0, on } = {}) => put(x, y, () => { if (robot.canvas.width) g.drawImage(robot.canvas, -size / 2, -size * .755, size, size); if (on) { g.scale(size / 100, size / 100); on(); } }, turn, 1 + squash, 1 - squash);

/** 除夕, 元旦, 圣诞节. Fireworks over a robot in a party hat. */
export const ROCKETS = [[1, 300, 1010, 300], [1.5, 800, 900, 340], [2.5, 540, 1080, 270], [3.5, 230, 860, 300], [4, 850, 1090, 310], [5, 540, 880, 370], [6, 260, 1070, 280], [6.5, 820, 900, 330], [7.5, 500, 960, 340]];
function holiday() {
  const { name, day } = you, robot = actor("egg"), stars = Array.from({ length: 46 }, (_, i) => [chance(i) * W, 220 + chance(i + 50) * 1000, 2 + chance(i + 99) * 3]);
  const spark = ([at, x, y, r], n, t) => {
    const u = t - at, paint = [LIME, WHITE, PALE][n % 3]; if (u < -.6 || u > 2.4) return;
    if (u < 0) { const p = out(1 + u / .6), top = mix(1430, y, p); for (let k = 0; k < 7; k++) disc(x, top + k * 20 * (1 - p + .15), 8 - k, k ? DARK : paint); return; }
    // Streaks that run out and shorten from behind, then hang and sink; every other one is short.
    const open = out5(span(u, 0, 1.3)), tail = out(span(u, .12, 1.7)), fall = u * u * 24, gone = span(u, 1.1, 2.4), many = 26; g.lineCap = "round";
    for (let i = 0; i < many; i++) {
      const a = (i + n * .37) / many * TAU, long = r * (i % 2 ? .62 : 1) * (.93 + chance(n * 40 + i) * .14), k = 1 - gone * (.6 + chance(n * 70 + i) * .8); if (k <= 0) continue;
      const far = long * open, near = Math.min(far, long * (.12 + tail * .8)), drop = fall * (.6 + .4 * Math.abs(Math.cos(a))); g.lineWidth = (i % 2 ? 9 : 12) * k; g.strokeStyle = i % 2 ? WHITE : paint;
      g.beginPath(); g.moveTo(x + Math.cos(a) * near, y + Math.sin(a) * near + drop * .8); g.lineTo(x + Math.cos(a) * far, y + Math.sin(a) * far + drop); g.stroke();
    }
    if (u < .25) disc(x, y, 60 * (1 - u / .25), WHITE);
  };
  return { time: 9, bar: WHITE, draw(t) {
    rect(0, 0, W, H, INK); stars.forEach(([x, y, r], i) => { g.globalAlpha = .35 + .3 * Math.sin(t * 1.3 + i); disc(x, y, r, WHITE); }); g.globalAlpha = 1;
    ROCKETS.forEach((rocket, n) => spark(rocket, n, t)); rect(0, 1470, W, H - 1470, NIGHT);
    shout(T.holiday.on(T.holiday[name]), 84, 254, 128, t, .15, LIME); shout(T.holiday.too, 84, 406, 128, t, .65, WHITE);
    const p = clamp((t - .9) / .5), beat = t > 1.6 ? Math.abs(Math.sin((t - 1.5) * TAU)) : 0; robot.mood = t > 1.4 ? "smiling" : "idle";
    if (p) { g.fillStyle = "#1b1b1e"; g.beginPath(); g.ellipse(540, 1512, 190 - beat * 26, 26, 0, 0, TAU); g.fill();
      stand(robot, 540, 1510 - 1500 * (1 - p * p) - beat * 34, 760, { squash: ring(t, 1.4, .5) * .18, turn: Math.sin((t - 1.5) * Math.PI) * .05 * clamp(t - 1.6), on: () => hat() }); }
    facts([[T.date(day), T.holiday[name]], [big(day.tokens), T.holiday.used]], { y: 1620, cols: 2, t, at: 2.2, fg: WHITE, sub: SOFT, line: LIME }); } };
}
/** Pulled down over the egg's top: at the brim, 46.5 above its feet, the egg is 13 to a side and the hat a little more. No ink in it, which the night would swallow. */
const hat = () => {
  const brim = -46.5, tip = -79, half = 14.4, sag = 9; g.beginPath(); g.moveTo(-half, brim); g.lineTo(-1.2, tip); g.lineTo(1.2, tip); g.lineTo(half, brim); g.quadraticCurveTo(0, brim + sag, -half, brim); g.closePath(); g.fillStyle = LIME; g.fill();
  g.save(); g.clip(); for (let i = 0; i < 5; i++) put(0, brim - 3 - i * 8, () => rect(-22, -1.9, 44, 3.8, DARK), -.32); g.restore();
  g.lineCap = "round"; g.lineWidth = 3.4; g.strokeStyle = DARK; g.beginPath(); g.moveTo(-half, brim); g.quadraticCurveTo(0, brim + sag, half, brim); g.stroke(); disc(0, tip, 4.2, WHITE);
};

/** A quiet stretch of two weeks or more, slept through on the calendar until the day of the return. */
export const WAKES = 4;
/** When each day of the calendar comes up before the return, for the sound: one click to a day that is seen to come, and none without. */
export const CELLS = [];
function back() {
  const { quiet, left, returned, after } = you, { days } = D, robot = actor("ghost"), rows = 6, cell = 118, step = 132;
  // Six weeks: from the week it was last used where the return is still among them, else the six that end with the return.
  const week = returned.at - returned.weekday, first = Math.max(0, week - (rows - 1) * 7, Math.min(week - (rows - 2) * 7, left.at - left.weekday)), list = days.slice(first, first + rows * 7 - days[first].weekday).map((x, k) => ({ ...x, k, x: 84 + x.weekday * step, y: 740 + Math.floor((k + days[first].weekday) / 7) * step }));
  const home = list.find((x) => x.at === returned.at), nap = list.filter((x) => x.at > left.at && x.at < returned.at), cx = 540, cy = nap[Math.floor(nap.length / 2)].y + cell + 60;
  // The days before the pause, however few are on the calendar, and the empty ones straight after them.
  const used = list.filter((x) => x.at <= left.at), pace = Math.min(.14, .9 / Math.max(1, used.length)), lapse = .12 + used.length * pace + .2, FULL = 3.6;
  used.forEach((x, i) => x.up = .12 + i * pace); nap.forEach((x, i) => x.up = lapse + i / nap.length * (FULL - lapse));
  for (const x of [...used, ...nap]) CELLS.push({ at: x.up, column: x.weekday, empty: x.at > left.at });
  const pages = (t, lit) => list.forEach((x) => {
    const gap = x.at > left.at && x.at < returned.at, late = x.at >= returned.at, at = late ? WAKES + (x.at - returned.at) * .1 : x.up, p = pop(t, at, .3); if (!p) return;
    put(x.x + cell / 2, x.y + cell / 2, () => { const own = x === home; if (gap || !x.tokens) { g.lineWidth = 5; g.strokeStyle = lit ? DARK : DIM; g.beginPath(); g.roundRect(-cell / 2 + 3, -cell / 2 + 3, cell - 6, cell - 6, 22); g.stroke(); } else rect(-cell / 2, -cell / 2, cell, cell, lit ? INK : own ? WHITE : LIME, 24);
      type(x.d === 1 || !x.k ? `${x.m + 1}/${x.d}` : `${x.d}`, 0, 13, 36, gap || !x.tokens ? lit ? "#5c7312" : "#77777f" : lit ? own ? WHITE : LIME : INK, "center", 800, 0); }, 0, p * (x === home ? 1 + ring(t, WAKES, .7) * .12 : 1)); });
  return { time: 9, bar: (t) => t < WAKES + .35 ? WHITE : INK, draw(t) {
    const wake = t >= WAKES, flood = inout(span(t, WAKES + .1, WAKES + .7)), gone = clamp(Math.round((t - lapse) / (FULL - lapse) * quiet), 0, quiet);
    const dark = () => { rect(0, 0, W, H, INK); if (gone) { const [before, n, after] = T.away.gap(gone), parts = [[before, 128, WHITE], [n, 230, LIME], [after, 128, WHITE]].filter(([s]) => s), long = parts.reduce((sum, [s, size]) => sum + width(s, size, 900, -.03) + 24, -24), k = Math.min(1, 912 / long); let x = 84; for (const [s, size, fill] of parts) { type(s, x, 420, size * k, fill, "left", 900, -.03); x += (width(s, size, 900, -.03) + 24) * k; } } pages(t, false); };
    const day = () => { rect(0, 0, W, H, LIME); fit(T.away.line(quiet), 84, 246, 72, 912, INK, "left", 800); shout(T.away.date(returned), 84, 400, 128, t, WAKES + .5, INK); shout(T.away.back, 84, 550, 128, t, WAKES + 1, INK); pages(t, true); };
    if (flood < 1) dark(); if (flood) clip(() => g.arc(home.x + cell / 2, home.y + cell / 2, 1900 * flood, 0, TAU), day);
    // Asleep in the middle of the empty days; then up, across to the day of the return, and glad.
    const drop = clamp((t - 1.5) / .45), leap = clamp((t - WAKES - .55) / .55), hx = home.x + cell / 2; robot.mood = !wake || t > WAKES + 1 ? "smiling" : "idle";
    if (!drop) return; const breath = Math.sin(t * 2.4) * .025, x = mix(cx, hx, inout(leap)), y = mix(cy, home.y - 4, leap) - 300 * Math.sin(leap * Math.PI) - 900 * (1 - drop * drop);
    stand(robot, x, y, mix(560, 470, leap), { turn: wake ? mix(.5, 0, out(span(t, WAKES, WAKES + .25))) : .5, squash: wake ? ring(t, WAKES, .5) * .2 + ring(t, WAKES + 1.1, .6) * .2 : breath });
    if (!wake) for (let i = 0; i < 3; i++) { const u = (t * .45 + i / 3) % 1; if (t < 2) break; g.globalAlpha = Math.sin(u * Math.PI); type("Z", cx + 150 + u * 130 + Math.sin(u * 7) * 14, cy - 330 - u * 210, 44 + u * 46, WHITE, "left", 900); g.globalAlpha = 1; }
    facts([[T.days(quiet), T.away.quiet], [T.days(after), T.away.after]], { y: 1610, cols: 2, t, at: WAKES + 1.9, fg: INK, sub: "#43520f", line: INK }); } };
}

/** Weekends kept free: their cells come off the year and make the cloth of a deckchair. */
export const LIFTS = 2.2, LIES = 3.6;
function weekend() {
  const { all, free, week } = you, { days } = D, robot = actor("cat"), pitch = 912 / 53, size = 13, top = 560;
  const cells = days.map((x) => ({ x: 84 + Math.floor((x.at + days[0].weekday) / 7) * pitch, y: top + x.weekday * 19, end: x.weekday > 4, used: x.tokens }));
  const ends = cells.filter((x) => x.end); ends.forEach((x, i) => { x.u = (i % 26 + .5) / 26; x.v = (Math.floor(i / 26) + .5) / 4; x.at = LIFTS + chance(i) * .5; x.dark = Math.floor(i % 26 / 2) % 2; });
  // The seat, from the head at the left to the feet at the right: two flat pieces of one cloth.
  const HEAD = [225, 1090], SEAT = [560, 1400], FEET = [905, 1340], along = (u) => u < .55 ? [mix(HEAD[0], SEAT[0], u / .55), mix(HEAD[1], SEAT[1], u / .55)] : [mix(SEAT[0], FEET[0], (u - .55) / .45), mix(SEAT[1], FEET[1], (u - .55) / .45)];
  const bar = (a, b, w, fill) => { g.lineCap = "round"; g.lineWidth = w; g.strokeStyle = fill; g.beginPath(); g.moveTo(...a); g.lineTo(...b); g.stroke(); };
  return { time: 9, bar: INK, draw(t) {
    const sun = out5(span(t, .1, 1.1)); rect(0, 0, W, H, LIME); dots(0, 780, W, 700, 38, (x, y) => clamp(.85 - Math.hypot(x - 880, y - 930) / 560) * .8 * sun, "#e6f7a6"); disc(880, mix(1300, 930, sun), 190, WHITE); rect(0, 1480, W, H - 1480, PAPER);
    const whole = free === all; shout(T.weekend.free(free), 84, 254, 128, t, .15, INK); shout(T.weekend.kept(whole), 84, 398, 112, t, .65, INK);
    const wipe = span(t, .8, 1.9) * 960; g.fillStyle = INK; for (const c of cells) if (!c.end && c.x - 84 < wipe) { g.globalAlpha = c.used ? 1 : .18; g.fillRect(c.x, c.y, size, size); } g.globalAlpha = 1;
    const frame = pop(t, LIFTS + .5, .4), give = ring(t, LIES + .45, .7) * 16; if (frame) { g.globalAlpha = clamp(frame); for (const [from, to] of [[[318, 1180], [276, 1478]], [SEAT, [SEAT[0] - 20, 1478]], [[830, 1352], [866, 1478]]]) bar(from, to, 20, INK); bar([HEAD[0] - 14, HEAD[1] - 12], SEAT, 24, INK); bar(SEAT, [FEET[0] + 16, FEET[1] - 2], 24, INK); g.globalAlpha = 1; }
    const cloth = span(t, LIFTS + 1, LIFTS + 1.3);
    if (cloth < 1) for (const c of ends) { if (c.x - 84 >= wipe) continue; const p = inout(span(t, c.at, c.at + .8)), [ax, ay] = along(c.u), slope = c.u < .55 ? .747 : -.172, tx = ax + (c.v - .5) * 74 * Math.sin(-slope) , ty = ay - 22 + (c.v - .5) * 74 * Math.cos(slope) + give * Math.sin(c.u * Math.PI);
      put(mix(c.x + size / 2, tx, p), mix(c.y + size / 2, ty, p) - Math.sin(p * Math.PI) * 120, () => rect(-size / 2, -size / 2, size, size, p > .8 ? c.dark ? INK : DARK : WHITE, cloth ? 0 : 2), slope * p, mix(1, 1.9 + cloth * .35, p), mix(1, 1.5 + cloth * .1, p)); }
    // Once they have all come down, one piece of cloth.
    if (cloth) { g.globalAlpha = cloth; for (let i = 0; i < 13; i++) for (const [a, b] of [[HEAD, SEAT], [SEAT, FEET]]) { // Each of its two flat pieces has its own slope, and a stripe may cross the fold.
      const first = a === HEAD, u = clamp(i / 13, first ? 0 : .55, first ? .55 : 1), v = clamp((i + 1) / 13, first ? 0 : .55, first ? .55 : 1); if (v <= u) continue;
      const long = Math.hypot(b[0] - a[0], b[1] - a[1]), nx = (b[1] - a[1]) / long, ny = -(b[0] - a[0]) / long, [ax, ay] = along(u), [bx, by] = along(v), da = give * Math.sin(u * Math.PI), db = give * Math.sin(v * Math.PI);
      poly([[ax + nx * 52, ay + ny * 52 + da], [bx + nx * 52, by + ny * 52 + db], [bx - nx * 14, by - ny * 14 + db], [ax - nx * 14, ay - ny * 14 + da]], i % 2 ? INK : DARK); }
      g.globalAlpha = 1; }
    const p = clamp((t - LIES) / .45); robot.mood = t > LIES + .45 ? "smiling" : "idle";
    // Where the cat's own outline touches both the back and the seat of the cloth.
    if (p) stand(robot, 665, 1299 - 1500 * (1 - p * p) + give, 560, { turn: -.62, on: () => { const s = clamp((t - LIES - .9) / .35); if (s) put(0, -30 * (1 - s * s), () => shades()); } });
    facts([[T.weekend.count(free), T.weekend.name(whole, all)], [T.days(week), T.weekend.week]], { y: 1620, cols: 2, t, at: LIES + .8, fg: INK, sub: GREY, line: INK }); } };
}
/** Over the cat's eyes. */
const shades = () => { const y = EYES; rect(-15, y - 1.2, 26, 2.4, INK); for (const x of [-9.4, 3.4]) { rect(x - 6.2, y - 2.4, 12.4, 10.4, INK, 3.8); put(x - 1.6, y + .6, () => rect(0, 0, 1.6, 4.6, "#ffffff80", .8), .5); } };
const EYES = -36;

/** One tool all year: every other place is dark. */
export const LIGHTS = 2, GROWS = 3.2, MONTH = (m) => 4.6 + m * .125;
function one() {
  const { tool, months, used } = you, here = 6, seats = Array.from({ length: 16 }, (_, i) => [84 + 114 + i % 4 * 228, 700 + Math.floor(i / 4) * 228]), steady = months.every(Boolean);
  return { time: 9, bar: WHITE, draw(t) {
    rect(0, 0, W, H, INK); shout(T.one.only, 84, 244, 104, t, .15, WHITE);
    const on = pop(t, LIGHTS, .4), grow = inout(span(t, GROWS, GROWS + .8)), [sx, sy] = seats[here], x = mix(sx, 540, grow), y = mix(sy, 960, grow), r = mix(84, 240, grow);
    if (on) dots(0, 420, W, 1060, 40, (a, b) => clamp(1 - Math.hypot(a - x, b - y) / (r * 2.5)) * .62 * clamp(on), "#46551a");
    seats.forEach(([a, b], i) => { const p = pop(t, .4 + (i % 4 + Math.floor(i / 4)) * .14, .35) * (1 - out5(span(t, GROWS, GROWS + .5))); if (p <= 0 || i === here && on) return; put(a, b, () => { g.setLineDash([16, 15]); g.lineCap = "round"; disc(0, 0, 78, null, DIM, 6); g.setLineDash([]); }, 0, p); });
    if (on) put(x, y, () => { disc(0, 0, r, LIME); logo(tool, r * .56, INK); }, 0, on * (1 + ring(t, GROWS + .8, .6) * .06));
    const p = out5(span(t, GROWS + .5, GROWS + .8)); if (p) clip(() => g.rect(0, 300, W, 190), () => stretch(tool.name, 84, 322 + 190 * (1 - p), 912, 140, LIME));
    months.forEach((v, m) => { const q = pop(t, MONTH(m) - .1, .25); if (q) put(84 + 38 + m * 76, 1410, () => { if (v) disc(0, 0, 30, LIME); else disc(0, 0, 27, null, DIM, 5); type(`${m + 1}`, 0, 10, 28, v ? INK : SOFT, "center", 800, 0); }, 0, q); });
    facts([[T.days(used), T.one.days], [T.one.months(months.filter(Boolean).length), steady ? T.one.steady : T.one.used]], { y: 1560, cols: 2, t, at: 6.3, fg: WHITE, sub: SOFT, line: LIME }); } };
}

/** Its place among the posters, or -1. */
export const SPECIAL = you ? posters.length - 1 : -1;
if (you) {
  posters.splice(SPECIAL, 0, { holiday, back, weekend, one }[you.kind]()); LEAD.splice(SPECIAL, 0, 0);
  // It opens as a present does: from a ribbon's width across the middle, then up and down.
  masks.splice(SPECIAL, 0, (p) => { const wide = clamp(p * 2.2), tall = clamp(p * 1.9 - .9); g.rect(540 - 540 * wide, 960 - Math.max(12, 960 * tall), 1080 * wide, Math.max(24, 1920 * tall)); });
}
