// Drawing on a flat 1080 × 1920 page.
import { sans } from "./words.js";
export const INK = "#1b1b1e", LIME = "#c8f03c", DARK = "#9dc41a", PALE = "#ddf290", PAPER = "#f5f5f1", WHITE = "#ffffff", GREY = "#6e6e68", TAU = Math.PI * 2, W = 1080, H = 1920;
export const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v)), span = (t, a, b) => clamp((t - a) / (b - a)), mix = (a, b, p) => a + (b - a) * p, out = (p) => 1 - (1 - p) ** 3, out5 = (p) => 1 - (1 - p) ** 5, inout = (p) => p < .5 ? 4 * p ** 3 : 1 - (-2 * p + 2) ** 3 / 2, back = (p) => p <= 0 ? 0 : p >= 1 ? 1 : 1 + 2.7 * (p - 1) ** 3 + 1.7 * (p - 1) ** 2;
export const pop = (t, at, d = .45) => back(span(t, at, at + d)), ring = (t, at, d = .8) => { const p = (t - at) / d; return p < 0 || p > 1 ? 0 : Math.exp(-5 * p) * Math.cos(p * 20); };
/** What is drawn on. Until a page takes over, a scratch canvas to measure type with. */
export let g = document.createElement("canvas").getContext("2d"); const family = sans; export const use = (c) => { g = c; };
export const font = (size, weight = 800, track = -.02) => { g.font = `${weight} ${size}px ${family}`; g.letterSpacing = `${size * track}px`; };
export const type = (s, x, y, size, fill = INK, align = "left", weight = 800, track = -.02) => { font(size, weight, track); g.textAlign = align; g.fillStyle = fill; g.fillText(s, x, y); };
export const put = (x, y, f, a = 0, sx = 1, sy = sx) => { g.save(); g.translate(x, y); if (a) g.rotate(a); if (sx !== 1 || sy !== 1) g.scale(sx, sy); f(); g.restore(); };
export const rect = (x, y, w, h, fill, r = 0) => { g.fillStyle = fill; if (!r) { g.fillRect(x, y, w, h); return; } g.beginPath(); g.roundRect(x, y, w, h, Math.min(r, Math.abs(w) / 2, Math.abs(h) / 2)); g.fill(); };
export const disc = (x, y, r, fill, line, width = 6) => { g.beginPath(); g.arc(x, y, Math.max(0, r), 0, TAU); if (fill) { g.fillStyle = fill; g.fill(); } if (line) { g.lineWidth = width; g.strokeStyle = line; g.stroke(); } };
export const poly = (pts, fill) => { g.beginPath(); pts.forEach(([x, y], i) => i ? g.lineTo(x, y) : g.moveTo(x, y)); g.closePath(); if (fill) { g.fillStyle = fill; g.fill(); } };
export const clip = (f, draw) => { g.save(); g.beginPath(); f(); g.clip(); draw(); g.restore(); };
const sizes = new Map(); const measure = (s, weight) => { const k = s + weight + family; if (!sizes.has(k)) { font(300, weight, -.03); g.textAlign = "left"; const m = g.measureText(s); sizes.set(k, [-m.actualBoundingBoxLeft, m.actualBoundingBoxRight, -m.actualBoundingBoxAscent, m.actualBoundingBoxDescent]); } return sizes.get(k); };
/** Text pulled to fill a box exactly. */
export const stretch = (s, x, y, w, h, fill, weight = 900) => { if (w <= 0 || h <= 0) return; const [l, r, a, d] = measure(s, weight); put(x, y, () => { font(300, weight, -.03); g.textAlign = "left"; g.fillStyle = fill; g.fillText(s, -l, -a); }, 0, w / (r - l), h / (d - a)); };
export const width = (s, size, weight = 800, track = -.02) => { font(size, weight, track); return g.measureText(s).width; };
/** A line of type made smaller where it would be longer than `room`. */
export const fit = (s, x, y, size, room, fill, align = "left", weight = 800, track = -.02) => type(s, x, y, size * Math.min(1, room / Math.max(1, width(s, size, weight, track))), fill, align, weight, track);
/** Figures with their names, in columns. Each may arrive at its own moment. */
export const facts = (list, { x = 84, y, w = 912, cols = 3, row = 190, size = 66, name = 31, t, at, step = .09, fg = INK, sub = GREY, line = fg, from = 50, most = 99 }) => list.filter(Boolean).slice(0, most).forEach(([v, n], i) => { const p = out(span(t, at + i * step, at + i * step + .4)); if (!p) return; const gap = 28, cw = (w - gap * (cols - 1)) / cols, cx = x + (i % cols) * (cw + gap), cy = y + Math.floor(i / cols) * row + (1 - p) * from; g.globalAlpha = p; if (line) rect(cx, cy, cw * p, 6, line); fit(v, cx, cy + size + 14, size, cw, fg); fit(n, cx, cy + size + 60, name, cw + gap * .3, sub, "left", 600, 0); g.globalAlpha = 1; });
export const page = (el) => { const c = document.getElementById(el); c.width = W; c.height = H; return c.getContext("2d"); };
