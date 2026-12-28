// A made-up year. Every figure on the pages is worked out from here, so the pages agree with one another.
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
let seed = 20261225; export const random = () => { seed = Math.imul(seed ^ seed >>> 15, 1 | seed); seed ^= seed + Math.imul(seed ^ seed >>> 7, 61 | seed); return ((seed ^ seed >>> 14) >>> 0) / 4294967296; };
export const YEAR = 2026, monthLength = (m) => new Date(YEAR, m + 1, 0).getDate();
export const months = [310, 280, 420, 390, 520, 610, 580, 640, 840, 770, 710, 730]; // Millions of tokens.
export const total = months.reduce((a, b) => a + b); // 6,800
export const WEEK = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
/** 万 and 亿, from millions. */
export const big = (m) => m < 1 ? `${(m * 100).toFixed(2)} 万` : m >= 100 ? `${+(m / 100).toFixed(1)} 亿` : `${Math.round(m * 100).toLocaleString("en-US").replace(",", "")} 万`;

export const days = []; for (let m = 0; m < 12; m++) for (let d = 1; d <= monthLength(m); d++) days.push({ m, d, at: days.length, weekday: (new Date(YEAR, m, d).getDay() + 6) % 7 });
export const day = (m, d) => days.find((x) => x.m === m - 1 && x.d === d);
const run = day(9, 3).at, kept = [day(1, 2).at, day(6, 18).at, day(11, 4).at, day(3, 12).at, day(5, 21).at, day(8, 13).at], quiet = new Set([0, run - 1, run + 24]);
while (quiet.size < 59) { const i = Math.floor(random() * 365); if ((i < run - 1 || i > run + 24) && !kept.includes(i) && random() < (days[i].weekday > 4 ? 1 : .55)) quiet.add(i); }
export const best = day(9, 24);
for (let m = 0; m < 12; m++) { const own = days.filter((x) => x.m === m && !quiet.has(x.at)), rest = own.filter((x) => x !== best), left = months[m] - (own.length > rest.length ? 51 : 0);
  for (const x of rest) x.w = (.5 + random()) * [1, 1.08, 1.12, 1.15, 1, .72, .8][x.weekday]; const sum = rest.reduce((a, x) => a + x.w, 0);
  for (const x of days.filter((x) => x.m === m)) x.tokens = quiet.has(x.at) ? 0 : x === best ? 51 : x.w / sum * left; }
export const active = days.filter((x) => x.tokens).length;
export const weekdays = WEEK.map((_, w) => { const own = days.filter((x) => x.weekday === w); return own.reduce((a, x) => a + x.tokens, 0) / own.length; });
export const reached = (goal) => { let sum = 0; return days.find((x) => (sum += x.tokens) >= goal); };
export const label = (x) => `${x.m + 1} 月 ${x.d} 日`;

export const hours = [180, 115, 51, 20, 8, 2, 2, 4, 10, 25, 40, 55, 50, 48, 60, 66, 62, 58, 50, 64, 78, 225, 246, 256];
const allHours = hours.reduce((a, b) => a + b); export const quarters = [0, 6, 12, 18].map((h) => Math.round(hours.slice(h, h + 6).reduce((a, b) => a + b) / allHours * 100));

/** Shares per month pulled until both the months and the year's shares come out. */
const settle = (rows, shares) => { const t = rows.map((r) => r.slice()); for (let k = 0; k < 400; k++) { t.forEach((r, i) => { const s = r.reduce((a, b) => a + b), f = total * shares[i] / 100 / s; r.forEach((_, m) => r[m] *= f); }); for (let m = 0; m < 12; m++) { const s = t.reduce((a, r) => a + r[m], 0); t.forEach((r) => r[m] *= months[m] / s); } } return t; };
export const models = [["Claude Opus", 41, 5380, 241], ["GPT-5.6 Sol", 23, 2210, 168], ["Claude Sonnet", 17, 1480, 173], ["GPT-5.6 mini", 11, 390, 96], ["GLM-5", 8, 360, 61]].map(([name, share, cost, used]) => ({ name, share, cost, used }));
settle([[1, 1, 2, 4, 3, 4, 6, 6, 8, 8, 7, 7], [0.01, 0.01, 1, 2, 6, 7, 3, 3, 3, 3, 3, 3], [6, 6, 5, 3, 2, 2, 2, 1, 1, 1, 1, 1], [2, 2, 2, 2, 1.5, 1.5, 1.5, 1, 1, 1, 1, 1], [.01, .01, .01, .01, .5, 1, 1, 3, 1.5, 1, 1, 1]], models.map((x) => x.share)).forEach((r, i) => { models[i].months = r; models[i].top = r.indexOf(Math.max(...r)); });
export const leaders = months.map((_, m) => models.reduce((a, b) => b.months[m] > a.months[m] ? b : a));
export const tools = [["Claude Code", 58, 268], ["Codex", 29, 173], ["Cursor", 9, 74], ["OpenCode", 4, 31]].map(([name, share, used]) => ({ name, share, used }));
settle([[7, 7, 7, 6, 5, 5, 6, 6, 6, 7, 6, 6], [.01, .01, 1, 3, 5, 5, 3, 3, 3, 3, 3, 3], [2, 2, 2, 1, .5, .2, .2, .2, .2, .2, .2, .2], [.01, .01, .01, .01, .01, .5, .6, 1, .5, .3, .2, .1]], tools.map((x) => x.share)).forEach((r, i) => tools[i].months = r.map((v) => v < 1.5 ? 0 : v));
export const projects = [["pulse", 38, 1176, 214], ["agent-lab", 21, 658, 132], ["notes-site", 14, 427, 97], ["web-kit", 12, 391, 88], ["scripts", 8, 244, 71]].map(([name, share, sessions, used]) => ({ name, share, sessions, used }));
export const sessions = 3214, before = 2830, cost = 9820, paid = 2400;
/** Millions: cache reads are 89% of everything sent in. */
export const parts = [["读取缓存", 5967], ["写入缓存", 470], ["新的输入", 268], ["模型输出", 95]];
