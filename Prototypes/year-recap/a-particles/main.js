import { Robot } from "../robots/robots.js";
import { Painter, mul, lens, look } from "./gl.js";
import { random, YEAR, days, best, hours, months, label, models as ranked } from "./data.js";
import { pages, stops } from "./pages.js";
import { Player } from "../shared/sound.js";
import { compose, Score } from "./score.js";

const $ = (id) => document.getElementById(id), W = 1080, H = 1920, TAU = Math.PI * 2;
const hex = (h) => [h >> 16 & 255, h >> 8 & 255, h & 255].map((v) => v / 255);
const INK = hex(0x1b1b1e), LIME = hex(0xc8f03c), DARK = hex(0x9dc41a), PALE = hex(0xddf290), PAPER = hex(0xf5f5f1), WHITE = [1, 1, 1], DIM = hex(0x55554f);
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v)), span = (t, a, b) => clamp((t - a) / (b - a)), mix = (a, b, p) => a + (b - a) * p;
const out3 = (p) => 1 - (1 - p) ** 3, out5 = (p) => 1 - (1 - p) ** 5, inout = (p) => p < .5 ? 4 * p ** 3 : 1 - (-2 * p + 2) ** 3 / 2;
const back = (p) => 1 + 2.4 * (p - 1) ** 3 + 1.4 * (p - 1) ** 2, spring = (p) => p <= 0 ? 0 : p >= 1 ? 1 : 1 - Math.exp(-6 * p) * Math.cos(p * 14);

for (const el of document.querySelectorAll("[data-page]")) el.innerHTML = pages[el.dataset.page];

const painter = new Painter($("gl"));

// ---- The swarm: one crowd of dots that every scene rearranges.
const N = 52000, seeds = new Float32Array(N * 4).map(random);
const shape = (place) => { const at = new Float32Array(N * 3), tint = new Float32Array(N * 4); for (let i = 0; i < N; i++) { const [x, y, z, c, s] = place(i); at.set([x, y, z], i * 3); tint.set([...c, s], i * 4); } return { at, tint }; };
const letters = (text, size, y) => {
  const c = Object.assign(document.createElement("canvas"), { width: W, height: H }), g = c.getContext("2d", { willReadFrequently: true });
  g.font = `900 ${size}px -apple-system, "SF Pro Display", sans-serif`; g.textAlign = "center"; g.textBaseline = "middle"; g.letterSpacing = `${-size * .05}px`; g.fillText(text, W / 2 - size * .025, y);
  const d = g.getImageData(0, 0, W, H).data, on = []; for (let py = 0; py < H; py += 2) for (let px = 0; px < W; px += 2) if (d[(py * W + px) * 4 + 3] > 128) on.push([px - W / 2, H / 2 - py]); return on;
};
const year = letters("2026", 430, 900), total = hours.reduce((a, b) => a + b), DIAL = [0, 35];
const nothing = (spread) => shape(() => { const a = random() * TAU, r = 700 + random() * spread; return [Math.cos(a) * r, Math.sin(a) * r * 1.6, random() * 300, LIME, 0]; });
const shapes = [
  shape((i) => { if (i % 13 === 0) { const a = random() * TAU, r = 430 + random() * 800; return [Math.cos(a) * r, Math.sin(a) * r * 1.3 + 60, random() * 700 - 100, random() < .5 ? LIME : DIM, 2 + random() * 4]; }
    const [x, y] = year[Math.floor(random() * year.length)]; return [x, y, 0, random() < .82 ? LIME : random() < .5 ? PALE : DARK, 3.4 + random() * 2.2]; }),
  shape((i) => { const a = random() * TAU, r = 640 + 560 * random() ** .6; return [Math.cos(a) * r, Math.sin(a) * r * 1.35 + 60, random() * 500 - 150, random() < .8 ? INK : DARK, i % 3 ? 0 : 3 + random() * 7]; }),
  nothing(500), nothing(500),
  (() => { const pick = []; hours.forEach((v, h) => { for (let k = 0; k < Math.round(v / total * 1000) + 4; k++) pick.push(h); });
    return shape((i) => { if (i % 9 === 0) { const a = random() * TAU, r = 520 + random() * 900; return [Math.cos(a) * r, Math.sin(a) * r + 35, random() * 900 - 200, random() < .3 ? LIME : DIM, 1.5 + random() * 3]; }
      const h = pick[Math.floor(random() * pick.length)], length = 26 + 230 * hours[h] / 256, r = 232 + random() * length, side = (random() - .5) * (38 + r * .02), a = Math.PI / 2 - h / 24 * TAU, late = h >= 21 || h === 0;
      return [DIAL[0] + Math.cos(a) * r - Math.sin(a) * side, DIAL[1] + Math.sin(a) * r + Math.cos(a) * side, 0, late ? (random() < .85 ? LIME : PALE) : DIM, 3.2 + random() * 2]; }); })(),
  shape((i) => { if (i % 11 === 0) { const a = random() * TAU, r = 380 + random() * 900; return [Math.cos(a) * r, Math.sin(a) * r * 1.1 + 420, random() * 900 - 200, random() < .4 ? LIME : DIM, 1.5 + random() * 3.4]; } // A crescent among stars.
    for (;;) { const a = random() * TAU, r = 265 * random() ** .5, x = Math.cos(a) * r, y = Math.sin(a) * r; if (Math.hypot(x - 118, y - 62) > 218) return [x - 30, y + 415, 0, random() < .8 ? LIME : random() < .5 ? PALE : DARK, 3.4 + random() * 2.4]; } }),
  nothing(600), nothing(600), nothing(600), nothing(600), nothing(600),
  shape(() => { const a = random() * TAU, r = random() ** .5 * 1150; return [Math.cos(a) * r, Math.sin(a) * r, random() * 500, random() < .8 ? LIME : DARK, 1.6 + random() * 1.8]; }), // Where the opening starts from.
];
painter.loadSwarm(shapes, seeds); painter.loadBits(1100, random, [LIME, INK, WHITE, PALE, DARK, LIME]);

// ---- The city: twelve blocks of days, three to a row.
const first = Array.from({ length: 12 }, (_, m) => (new Date(YEAR, m, 1).getDay() + 6) % 7);
const place = (x) => [(x.m % 3 - 1) * 8.7 + x.weekday - 3, (Math.floor(x.m / 3) - 1.5) * 8 + Math.floor((x.d - 1 + first[x.m]) / 7) - 2.5];
const tall = (x) => (x.tokens / 44) ** 1.6 * 6.2;
const boxes = new Float32Array(days.length * 4), tints = new Float32Array(days.length * 4), heat = [hex(0xddf290), LIME, LIME, DARK];
days.forEach((x, i) => { const [px, pz] = place(x), c = x === best ? INK : !x.tokens ? hex(0xdadad3) : heat[Math.min(3, Math.floor(x.tokens / 51 * 4))]; boxes.set([px, pz, x.tokens ? .5 + tall(x) : .08, i / 365], i * 4); tints.set([...c, x === best ? 1 : 0], i * 4); });
painter.loadCity(boxes, tints);
const camera = (t) => { // Low over January, up the year, then out to all of it.
  const k = inout(span(t, .2, 4.4)), z = inout(span(t, 5.4, 6.6)), turn = mix(-1.0, -.62, k) + t * .018, [bx, bz] = place(best);
  const far = mix(mix(17, 72, k), 44, z), high = mix(mix(.26, .86, k), .60, z), c = [mix(mix(-7, 0, k), bx * .8, z), mix(mix(1.5, 0, k), 5.5, z), mix(mix(-9, 0, k), bz * .8, z)];
  const eye = [c[0] + Math.sin(turn) * Math.cos(high) * far, c[1] + Math.sin(high) * far, c[2] + Math.cos(turn) * Math.cos(high) * far];
  return mul(lens(.72, W / H, .5, 200), look(eye, c)); };
const project = (m, [x, y, z]) => { const w = m[3] * x + m[7] * y + m[11] * z + m[15]; return [(1 + (m[0] * x + m[4] * y + m[8] * z + m[12]) / w) * W / 2, (1 - (m[1] * x + m[5] * y + m[9] * z + m[13]) / w) * H / 2]; };

// ---- Letters that rise out of their own line.
for (const el of document.querySelectorAll("[data-chars]")) {
  let n = 0; const wrap = (node) => { for (const child of [...node.childNodes]) { if (child.nodeType === 3) { const f = document.createDocumentFragment(); for (const c of child.data.replace(/\s*\n\s*/g, "")) { const o = document.createElement("span"); o.className = "ch"; o.innerHTML = `<i></i>`; o.firstChild.textContent = c; o.firstChild.dataset.n = n++; f.append(o); } child.replaceWith(f); } else wrap(child); } };
  el.setAttribute("aria-label", el.textContent.trim()); wrap(el); el.chars = [...el.querySelectorAll(".ch>i")]; el.marks = [...el.querySelectorAll("em")];
}
const reels = $("reels"); reels.innerHTML = [6, 8].map((to, k) => `<span>${Array.from({ length: 20 + k * 10 + to + 1 }, (_, i) => i % 10).join("<br>")}</span>`).join("");

// ---- The models as discs, dropped once here and played back.
const paints = [["var(--lime)", "var(--ink)"], ["var(--ink)", "#fff"], ["#5c5c57", "#fff"], ["#9dc41a", "var(--ink)"], ["#dadad3", "var(--ink)"]], models = ranked.map((x, i) => [x.name, x.share, ...paints[i]]);
const FLOOR = 1640, discs = models.map(([name, share, bg, fg], i) => ({ r: 318 * Math.sqrt(share / 41), x: [430, 760, 250, 850, 560][i], y: -400 - [900, 0, 420, 1300, 1750][i], vx: [40, -60, 80, -90, 30][i], vy: 0, w: 0, a: (i % 2 ? .5 : -.5), name, share, bg, fg }));
const film = [], knocks = [], rung = new Map(), knock = (at, force, i) => { if (force < 160 || at - (rung.get(i) ?? -1) < .09) return; rung.set(i, at); knocks.push([.75 + at, force, discs[i].r]); };
for (let f = 0; f < 60 * 8; f++) { for (let s = 0; s < 8; s++) { const dt = 1 / 480, at = f / 60 + s * dt;
  for (const d of discs) { d.vy += 3600 * dt; d.x += d.vx * dt; d.y += d.vy * dt; d.a += d.w * dt; d.w *= .9985; d.vx *= .9995;
    if (d.y + d.r > FLOOR) { d.y = FLOOR - d.r; knock(at, d.vy, discs.indexOf(d)); if (d.vy > 0) d.vy *= d.vy > 120 ? -.42 : 0; d.vx *= .995; d.w = mix(d.w, d.vx / d.r, .05); }
    if (d.x - d.r < 40) { d.x = 40 + d.r; d.vx = Math.abs(d.vx) * .5; } if (d.x + d.r > W - 40) { d.x = W - 40 - d.r; d.vx = -Math.abs(d.vx) * .5; } }
  for (let a = 0; a < 5; a++) for (let b = a + 1; b < 5; b++) { const p = discs[a], q = discs[b], dx = q.x - p.x, dy = q.y - p.y, l = Math.hypot(dx, dy) || 1, gap = p.r + q.r + 8 - l; if (gap <= 0) continue;
    const nx = dx / l, ny = dy / l, mp = p.r ** 2, mq = q.r ** 2, sum = mp + mq; p.x -= nx * gap * mq / sum; p.y -= ny * gap * mq / sum; q.x += nx * gap * mp / sum; q.y += ny * gap * mp / sum;
    const v = (q.vx - p.vx) * nx + (q.vy - p.vy) * ny; if (v < 0) { knock(at, -v, p.r < q.r ? a : b); const j = -(v < -90 ? 1.38 : 1) * v / (1 / mp + 1 / mq); p.vx -= j * nx / mp; p.vy -= j * ny / mp; q.vx += j * nx / mq; q.vy += j * ny / mq; const slip = (q.vx - p.vx) * -ny + (q.vy - p.vy) * nx; p.w += slip / p.r * .04; q.w += slip / q.r * .04; } } }
  film.push(discs.map((d) => [d.x, d.y, d.a])); }
$("discs").innerHTML = discs.map((d) => `<div style="width:${2 * d.r}px;height:${2 * d.r}px;background:${d.bg};color:${d.fg};font-size:${d.r * .2}px"><span>${d.name}</span><b style="font-size:${d.r * .56}px">${d.share}%</b></div>`).join("");
$("rows").innerHTML = Array.from({ length: 11 }, () => `<div>${"pulse ".repeat(9)}</div>`).join("");

// ---- The tide.
const LEVEL = 1800, PAID = LEVEL * 2400 / 9820;
const level = (t) => t < .45 ? 0 : t < 2.4 ? PAID * spring(span(t, .45, 2.2)) : mix(PAID, LEVEL, back(span(t, 2.4, 4.3)));
const surface = (x, t, l) => l + Math.sin(x * .0062 + t * 2.1) * 26 + Math.sin(x * .0137 + t * 3.3 + 1) * 13;

const names = ["早起型", "白天型", "不定时型", "夜间型"], spun = Array.from({ length: 20 }, (_, i) => names[i % 4]); $("reel").firstChild.innerHTML = spun.map((n) => `<div>${n}</div>`).join("");
const REVEAL = 2.7;

const robots = { night: new Robot($("nightBot"), { figure: "mug", color: "#c8f03c", material: "fluffy", room: 1.5 }), walk: new Robot($("walkBot"), { figure: "mug", color: "#c8f03c", material: "fluffy", room: 1.5, mood: "working" }), card: new Robot($("cardBot"), { figure: "mug", color: "#c8f03c", material: "fluffy", room: 1.5, mood: "reset" }) };

// ---- The scenes. `ground` answers what is behind at t: [from, to, progress, x, y], each side a colour or a style.
const flat = (c) => [0, c], MARBLE = [1, INK], TIDE = [2, INK];
const wipe = (t, a = 0, d = 1.15) => inout(span(t, a, a + d)) * .98 + (t >= a + d ? .02 : 0);
const scenes = [
  { time: 6.5, settle: 5.5, bar: "#fff", ground: (t) => [MARBLE, flat(INK), wipe(t, 1.1, 1.3), 540, 1020], swarm: (t) => ({ uShow: span(t, 1.74, 2.1), uP: span(t, 1.76, 3.7), uAmp: 1500, uSwirl: 3.4, uSpin: 0, uPulse: 0 }), glow: .05,
    draw(t) { $("shake").style.transform = ""; } },
  { time: 9.5, settle: 9, bar: "#1b1b1e", ground: (t) => [flat(INK), flat(LIME), wipe(t), 540, 1020], swarm: (t) => ({ uP: span(t, .1, 1.5), uAmp: 900, uSwirl: 2, uSpin: t * .07, uShow: 1 - .86 * span(t, 2.6, 3.4), uPulse: Math.sin(Math.PI * span(t, 2.3, 3.1)) * .5 }),
    draw(t) { [...reels.children].forEach((el, k) => { const lines = 20 + k * 10 + [6, 8][k], p = out5(span(t, .75, 2.05 + k * .3)); el.style.transform = `translateY(${-440 * lines * p}px)`; const v = (out5(span(t + .02, .75, 2.05 + k * .3)) - p) * lines * 40; el.style.filter = v > 1 ? `blur(${Math.min(9, v)}px)` : ""; });
      const hit = t - 2.35, s = hit < 0 ? mix(.72, 1, out3(span(t, .6, 2.3))) : 1 + Math.exp(-hit * 7) * .16 * Math.cos(hit * 22); $("total").style.transform = `scale(${s})`; $("total").style.opacity = span(t, .5, .8);
      if (hit > 0 && hit < .6) $("shake").style.transform = `translate(${Math.sin(hit * 90) * 22 * (1 - hit / .6)}px,${Math.cos(hit * 77) * 26 * (1 - hit / .6)}px)`; else $("shake").style.transform = ""; }, shock: (t) => t - 2.35 },
  { time: 11, settle: 10, bar: "#1b1b1e", ground: (t) => [flat(LIME), flat(PAPER), wipe(t), 540, 960], swarm: (t) => ({ uP: span(t, 0, .9), uAmp: 700, uSwirl: 1, uSpin: .42, uPulse: 0 }),
    draw(t) { const m = camera(t), on = span(t, 4.0, 4.7) * (1 - span(t, 5.3, 5.8)); [...$("months").children].forEach((el, k) => { const [x, y] = project(m, [(k % 3 - 1) * 8.7, 0, (Math.floor(k / 3) - 1.5) * 8 + 3.9]); el.style.transform = `translate(${x}px,${y}px) translate(-50%,-50%)`; el.style.opacity = on; });
      const [bx, bz] = place(best), [x, y] = project(m, [bx, .5 + tall(best), bz]), p = span(t, 6.1, 6.7); $("pin").style.transform = `translate(${x}px,${y - 12}px)`; $("pin").style.opacity = p > 0 ? 1 : 0; $("pin").firstElementChild.style.transform = `scaleY(${out3(p)})`; const s = $("pin").lastElementChild; s.style.transform = `translateX(-50%) scale(${back(span(t, 6.3, 6.9))})`; s.style.opacity = span(t, 6.3, 6.5); } },
  { time: 8, settle: 7, bar: "#1b1b1e", ground: (t) => [flat(PAPER), flat(LIME), wipe(t), 540, 1100], draw() {} },
  { time: 10, settle: 9, bar: "#fff", ground: (t) => [flat(LIME), flat(INK), wipe(t), 540, 925], swarm: (t) => ({ uShow: span(t, .62, .85), uP: span(t, -.1, 2.5), uAmp: 700, uSwirl: 7.5, uSpin: 0, uPulse: Math.sin(Math.PI * span(t, 3.3, 3.8)) * .07 }), glow: .045,
    draw(t) { const h = Math.floor(clamp(inout(span(t, 1.5, 3.5)) * 23.99, 0, 23)); $("clock").textContent = `${h}:00`; $("clock").style.opacity = $("nightBot").style.opacity = span(t, 1, 1.5); robots.night.mood = h < 21 ? "idle" : "working"; $("nightBot").style.transform = `scale(${spring(span(t, 1, 2.2))})`; } },
  { time: 9.5, settle: 8.5, bar: "#fff", soft: true, ground: () => [flat(INK), flat(INK), 1, 540, 960], swarm: (t) => ({ uP: span(t, 0, 2), uAmp: 900, uSwirl: 2.4, uSpin: 0, uPulse: 0 }), glow: .05,
    draw(t) { const m = Math.round(mix(21 * 60, 28 * 60 + 37, inout(span(t, 1.5, 3.1)))); $("late").textContent = `${Math.floor(m / 60) % 24}:${String(m % 60).padStart(2, "0")}`; const hit = t - 3.1; $("late").style.opacity = span(t, 1.25, 1.6); $("late").style.transform = hit > 0 ? `scale(${1 + Math.exp(-hit * 8) * .14 * Math.cos(hit * 20)})` : ""; } },
  { time: 10, settle: 9, bar: "#1b1b1e", ground: (t) => [flat(INK), flat(PAPER), wipe(t), 540, 1500], swarm: (t) => ({ uP: span(t, 0, 1.1), uAmp: 900, uSwirl: -2, uSpin: 0, uPulse: 0 }),
    draw(t) { const up = inout(span(t, 3.6, 4.5)); $("discs").style.transform = `translate(${mix(0, 270, up)}px,${mix(0, 130, up)}px) scale(${mix(1, .5, up)})`; const f = clamp((t - .75) * 60, 0, film.length - 1), now = film[Math.floor(f)]; [...$("discs").children].forEach((el, i) => { const [x, y, a] = now[i], r = discs[i].r, level = inout(span(t, 2.6, 3.6)); el.style.transform = `translate(${x - r}px,${y - r}px) rotate(${a * (1 - level)}rad)`; }); } },
  { time: 8, settle: 7, bar: "#fff", ground: (t) => [flat(PAPER), flat(INK), wipe(t), 540, 1100], draw() {} },
  { time: 9, settle: 8, bar: "#1b1b1e", ground: (t) => [flat(INK), flat(LIME), wipe(t), 540, 960],
    draw(t) { [...$("rows").children].forEach((el, i) => { const dir = i % 2 ? 1 : -1, go = (1 - Math.exp(-1.5 * Math.max(0, t - .3))) * 1050 + t * 60, lean = Math.exp(-1.5 * Math.max(0, t - .3)) * 26 * dir; el.style.transform = `translateX(${-640 + dir * go * (.55 + (i * 7 % 5) * .1)}px) skewX(${-lean}deg)`; el.style.opacity = span(t, .35 + i * .03, .6 + i * .03); });
      const p = out5(span(t, 1.1, 1.7)), open = inout(span(t, 3.4, 4.2)); $("project").style.top = `${mix(640, 210, open)}px`; $("project").style.height = `${mix(640, 1500, open)}px`; $("project").style.clipPath = `polygon(0 ${50 - 50 * p}%,100% ${50 - 50 * p}%,100% ${50 + 50 * p}%,0 ${50 + 50 * p}%)`; $("project").style.transform = `skewY(${-9 * (1 - out5(span(t, 1.3, 2.1)))}deg)`; } },
  { time: 9.5, settle: 8.5, bar: "#1b1b1e", ground: (t) => [flat(LIME), flat(PAPER), wipe(t), 540, 960],
    draw(t) { const y = mix(0, 1176, clamp((t - stops[0]) / (stops.at(-1) - stops[0]))), p = span(t, .7, 1.1); $("line").style.opacity = p; $("line").firstChild.style.transform = `scaleY(${(y + 20) / 1240})`; $("walkBot").style.transform = `translate(0,${470 + y - 70}px) scale(${back(p)}) rotate(${Math.sin(t * 12) * 7 * (t < stops.at(-1) ? 1 : 0)}deg)`; robots.walk.mood = t < stops.at(-1) + .2 ? "working" : "reset"; } },
  { time: 10, settle: 9, name: "money", bar: "#fff", ground: (t) => [flat(PAPER), TIDE, wipe(t, 0, .95), 540, 960], level,
    draw(t) { const l = level(t), pts = []; for (let x = 0; x <= W; x += 36) pts.push(`${x}px ${H - surface(x, MONEY.start + t, l)}px`); const [up, down] = document.querySelectorAll(".tide"); up.style.clipPath = `polygon(0 0,${W}px 0,${[...pts].reverse().join(",")})`; down.style.clipPath = `polygon(0 ${H}px,${pts.join(",")},${W}px ${H}px)`;
      const money = t < 2.4 ? 2400 * out3(span(t, .45, 1.6)) : mix(2400, 9820, out3(span(t, 2.4, 4.2))), hit = t - 4.25;
      for (const el of [up, down]) { const [a, b, c, d, e] = el.children; a.style.opacity = span(t, .35, .6); b.textContent = `$${Math.round(money).toLocaleString("en-US")}`; b.style.opacity = span(t, .4, .65); c.style.top = `${H - PAID}px`; c.style.opacity = span(t, 1.4, 1.8); d.style.opacity = span(t, 4, 4.3); e.style.opacity = hit > 0 ? 1 : 0; e.style.transform = `scale(${hit > 0 ? 1 + Math.exp(-hit * 9) * 1.3 * Math.cos(hit * 14) : 2.3})`; }
      $("shake").style.transform = hit > .04 && hit < .5 ? `translate(${Math.sin(hit * 95) * 20 * (1 - hit * 2)}px,${Math.cos(hit * 80) * 20 * (1 - hit * 2)}px)` : ""; } },
  { time: 10, settle: 8, bar: "#fff", ground: (t) => t < REVEAL - .1 ? [TIDE, flat(INK), wipe(t), 540, 960] : [flat(INK), MARBLE, wipe(t, REVEAL - .1, 1), 540, 1045], bits: (t) => t - REVEAL,
    draw(t) { const r = $("reel").firstChild, p = out3(span(t, .7, 2.45)); r.style.transform = `translateY(${-250 * (spun.length - 1) * p}px)`; const g = $("guess"), leave = span(t, REVEAL - .15, REVEAL + .1); g.style.opacity = span(t, .5, .8) * (1 - leave); g.style.transform = `scale(${1 + leave * .5 + Math.max(0, t - 2.4) * .2})`;
      $("flash").style.opacity = t > REVEAL - .08 && t < REVEAL + .4 ? .95 * (1 - span(t, REVEAL, REVEAL + .4)) : 0;
      const k = span(t, REVEAL, REVEAL + 1.7), e = out5(k), idle = 1 - Math.exp(-Math.max(0, t - REVEAL - 1.4)), hx = (mouse.x / W - .5) * mouse.near, hy = (mouse.y / H - .5) * mouse.near;
      const ry = (1 - e) * 900 + idle * (Math.sin(t * .9) * 7 * (1 - mouse.near) + hx * 34), rx = (1 - e) * 28 + idle * (Math.cos(t * .7) * 4 * (1 - mouse.near) - hy * 26);
      $("card").style.transform = `translateY(${(1 - e) * 700}px) scale(${mix(.2, 1, e)}) rotateX(${rx}deg) rotateY(${ry}deg)`; $("cardWrap").style.opacity = k > 0 ? 1 : 0; $("card").style.setProperty("--fx", `${clamp(50 + ry * 3.2, -40, 140)}%`);
      $("shake").style.transform = t > 1.9 && t < REVEAL ? `translate(${Math.sin(t * 100) * 9 * span(t, 1.9, REVEAL)}px,${Math.cos(t * 83) * 9 * span(t, 1.9, REVEAL)}px)` : ""; } },
];

const MONEY = scenes.find((x) => x.name === "money"), DIALS = 4, CITY = 2; let clock = 0; for (const scene of scenes) { scene.start = clock; clock += scene.time; }

// ---- The wipe's edge, so the words are cut where the picture is.
const edge = (p, x, y, inset) => { const s = clamp(p / .5), grow = s * s * (3 - 2 * s), far = Math.max(0, 1.5 * p - inset) * H; let path = "";
  for (let i = 0; i < 96; i++) { const a = i / 96 * TAU, wob = (painter.noise(Math.cos(a) * 2.2 + p * 1.7, Math.sin(a) * 2.2 + p * 1.7) - .5) * .34 * grow, r = far / (1 + wob); path += `${i ? "L" : "M"}${(x + Math.cos(a) * r).toFixed(1)} ${(y - Math.sin(a) * r).toFixed(1)}`; }
  return path + "Z"; };

// ---- Sound.
const sound = new Player($("sound")), score = new Score(compose([...document.querySelectorAll("section")], { stops, knocks, reveal: REVEAL }), REVEAL); let waiting = false, idle = 0;
$("sound").addEventListener("click", () => $("sound").blur());

// ---- Playing.
const sections = [...document.querySelectorAll("section")], still = matchMedia("(prefers-reduced-motion: reduce)").matches;
let index = 0, t = 0, left = 0, playing = true, last = 0, held = false; const mouse = { x: -9999, y: -9999, near: 0, over: false };
$("progress").innerHTML = scenes.map(() => "<i></i>").join("");
const go = (i, at = 0) => { const to = clamp(i, 0, scenes.length - 1); left = to === index + 1 ? t : scenes[to - 1]?.time ?? 0; index = to; t = still ? scenes[index].settle : at; if (still) playing = false; score.turn(index, t); };
const parts = new Map(sections.map((el) => [el, Object.fromEntries(["in", "grow", "rise", "pop", "chars"].map((k) => [k, [...el.querySelectorAll(`[data-${k}]`)]]))]));
function words(section, t) {
  const has = parts.get(section);
  for (const el of has.in) { const p = out3(span(t, +el.dataset.in, +el.dataset.in + .6)), gone = el.dataset.out ? inout(span(t, +el.dataset.out, +el.dataset.out + .4)) : 0; el.style.opacity = p * (1 - gone) * (el.classList.contains("sub") ? .75 : 1); el.style.translate = `0 ${(1 - p) * 60 + gone * 120}px`; }
  for (const el of has.grow) el.style.transform = `scaleX(${out5(span(t, +el.dataset.grow, +el.dataset.grow + 1))})`;
  for (const el of has.rise) el.style.transform = `scaleY(${out5(span(t, +el.dataset.rise, +el.dataset.rise + 1))})`;
  for (const el of has.pop) { const p = span(t, +el.dataset.pop, +el.dataset.pop + .5); el.style.transform = p < 1 ? `perspective(600px) rotateX(${(1 - out3(p)) * -95}deg) scale(${p ? back(p) : 0})` : ""; }
  for (const el of has.chars) { const gone = el.dataset.out ? span(t, +el.dataset.out, +el.dataset.out + .35) : 0;
    for (const c of el.chars) { const p = out5(span(t, +el.dataset.chars + c.dataset.n * .035, +el.dataset.chars + c.dataset.n * .035 + .7)); c.style.transform = `translateY(${(1 - p) * 110 - inout(gone) * 115}%) rotate(${(1 - p) * 12}deg)`; }
    for (const m of el.marks) { const p = out3(span(t, +el.dataset.chars + .55, +el.dataset.chars + 1.1)); m.style.backgroundSize = `${p * 100 * (1 - clamp(gone * 3))}% 100%`; m.style.backgroundRepeat = "no-repeat"; } }
}
function frame() {
  const scene = scenes[index], section = sections[index], turning = index > 0 && t < 1.2, before = left + t;
  sections.forEach((el, i) => { el.classList.toggle("on", i === index || (turning && i === index - 1)); el.style.clipPath = ""; el.style.opacity = 1; });
  if (turning) { const [, , p, x, y] = scene.ground(t); scenes[index - 1].draw(before); words(sections[index - 1], before);
    sections[index - 1].style.opacity = scene.soft ? 1 - span(t, 0, .45) : 1; if (!scene.soft) sections[index - 1].style.clipPath = `path(evenodd,"M-6000 -6000H7000V8000H-6000Z${edge(p, x, y, 0)}")`; if (!scene.soft) section.style.clipPath = `path("${edge(p, x, y, .1275 * (1 - p))}")`; }
  $("flash").style.opacity = 0; scene.draw(t); words(section, t);
  const [a, b, p, x, y] = scene.ground(t), entering = index === CITY, leaving = index === CITY + 1 && p < 1, aim = mouse.over ? [mouse.x - W / 2, H / 2 - mouse.y] : [-9999, -9999];
  painter.begin({ uT: scene.start + t + idle, uWipe: p, uFrom: [x, H - y], uLevel: (index === scenes.indexOf(MONEY) + 1 ? level(before) : scene.level?.(t)) ?? 0 });
  painter.back({ uA: a[1], uSA: a[0], uB: b[1], uSB: b[0], uShock: scene.shock?.(t) ?? 0, uMouse: mouse.over ? [mouse.x, H - mouse.y] : [-9999, -9999], uRush: index === 0 ? 1 : 0 });
  if (entering || leaving) { const time = entering ? t : before; painter.city({ uM: camera(time), uGrow: inout(span(time, .4, 4.2)), uDim: span(time, 5.5, 6.3), uSide: entering ? 1 : -1 }); }
  if (scene.swarm) painter.swarm(index, { uShow: 1, uMouse: aim, uCentre: index === DIALS ? DIAL : scene.soft ? [0, 200] : [0, 60], ...scene.swarm(t) }, scene.glow);
  const age = scene.bits?.(t) ?? 0; if (age > 0 && age < 5) painter.bits(age);
  [...$("progress").children].forEach((el, i) => el.style.setProperty("--v", i < index ? 1 : i > index ? 0 : clamp(t / scene.time))); $("progress").style.setProperty("--bar", turning && p * 1.5 * H < y - 46 ? scenes[index - 1].bar : scene.bar);
}
function tick(now) {
  requestAnimationFrame(tick); const dt = Math.min(.05, (now - last) / 1000); last = now;
  mouse.near += ((mouse.over ? 1 : 0) - mouse.near) * Math.min(1, dt * 6);
  const silent = !playing || held && now - pressed > 260; if (sound.on && sound.band && !document.hidden) { const { state } = sound.band.c; if (silent && state === "running") sound.band.c.suspend(); if (!silent && state === "suspended") sound.band.c.resume(); }
  if (waiting) idle += dt; if (playing && !held) { const band = sound.live; score.run(band, index, t, band?.now ?? 0); t += dt; if (t >= scenes[index].time && index < scenes.length - 1) go(index + 1); }
  frame();
}
const fit = () => { const { clientWidth: w, clientHeight: h } = document.documentElement, s = Math.min(w / W, h / H) * (w > h ? .965 : 1); $("stage").style.transform = `scale(${s}) translate(-50%,-50%)`; }; addEventListener("resize", fit); fit();
const local = (e) => { const r = $("stage").getBoundingClientRect(); return [(e.clientX - r.left) / r.width * W, (e.clientY - r.top) / r.height * H]; };
let pressed = 0; const stage = $("stage"), next = () => go(index + 1), previous = () => go(t > 1.2 ? index : index - 1), replay = () => { playing = true; go(0); };
stage.addEventListener("pointermove", (e) => { [mouse.x, mouse.y] = local(e); mouse.over = e.pointerType === "mouse"; }); stage.addEventListener("pointerleave", () => { mouse.over = false; held = false; });
const begin = () => { if (!waiting) return; waiting = false; $("start").classList.remove("on"); $("start").firstElementChild.blur(); replay(); };
$("start").addEventListener("click", begin);
stage.addEventListener("pointerdown", (e) => { if (waiting || e.target.closest("button")) return; pressed = performance.now(); held = true; });
stage.addEventListener("pointerup", (e) => { if (!held) return; held = false; if (performance.now() - pressed > 260) return; if (local(e)[0] < W * .3) previous(); else if (index < scenes.length - 1) next(); });
let theme = 0, hush; const say = (text) => { $("toast").textContent = text; $("toast").classList.add("on"); clearTimeout(hush); hush = setTimeout(() => $("toast").classList.remove("on"), 2200); };
$("actions").addEventListener("click", ({ target }) => { const { act } = target.dataset; if (act === "replay") replay(); if (act === "share") say("正式版会在这里导出视频和图片"); if (act === "theme") { theme = (theme + 1) % 3; $("card").dataset.theme = theme; robots.card.color = theme === 1 ? "#f5f5f1" : "#c8f03c"; } });
addEventListener("keydown", (e) => { if (waiting) { if (["ArrowRight", " ", "Enter"].includes(e.key)) { e.preventDefault(); begin(); } return; } if (e.key === "ArrowRight") next(); else if (e.key === "ArrowLeft") previous(); else if (e.key === " ") { e.preventDefault(); playing = !playing; } else if (e.key === "r" || e.key === "R") replay(); else if (e.key === "f" || e.key === "F") document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen(); });
window.demo = { score, times: scenes.map((x) => x.time), seek(i, at) { playing = false; go(i); t = at; frame(); }, play() { waiting = false; $("start").classList.remove("on"); playing = true; score.turn(index, t); }, get state() { return { index, t, playing }; } };
const ask = new URLSearchParams(location.search); if (ask.has("s")) { playing = false; go(+ask.get("s")); t = +ask.get("t") || 0; } else { go(0); if (!still) { playing = false; waiting = true; $("start").classList.add("on"); } }
requestAnimationFrame((now) => { last = now; tick(now); });
