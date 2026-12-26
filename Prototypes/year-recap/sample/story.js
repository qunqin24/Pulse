// Made-up years in the shape the app gives (Usage/YearStory.swift), for the prototype server only; the app does not ship this file.
// `?you=holiday|back|weekend|one|none` changes the days and the tools of the year, `?as=light|running|plain` the amount that is known.
import * as D from "../a-particles/data.js";
const M = 1e6, ask = new URLSearchParams(location.search), sum = (l) => l.reduce((a, b) => a + b, 0), at = (m, d) => D.day(m, d).at;
let days = D.days.map((x) => Math.round(x.tokens * M)), tools = D.tools.map((x, i) => ({ name: x.name, mark: ["claude", "openai", "cursor", "opencode"][i], days: x.used, months: x.months.map((v) => v * M), first: [1, 71, 3, 160][i] }));
const HOLIDAYS = [["lunarNewYearsEve", at(2, 16)], ["newYearsDay", 0], ["christmas", at(12, 25)]], quiet = (rest) => { days = days.map((v, i) => rest(i) ? 0 : v); }, you = ask.get("you");
if (you === "back") { const gap = +(ask.get("gap") ?? 23), end = at(4, 11), from = end - gap; quiet((i) => i > from && i <= end); days[from] ||= 12 * M; days[end + 1] ||= 12 * M; }
if (you === "weekend") quiet((i) => D.days[i].weekday > 4);
if (you === "one" || you === "none") quiet((i) => HOLIDAYS.some(([, d]) => d === i));
if (you === "one") tools = [{ ...tools[0], days: 0, months: D.months.map((v) => v * M) }];
const as = ask.get("as"), until = as === "running" ? at(12, 26) + 1 : 365, begin = as === "light" ? at(10, 3) : 0; days = days.slice(0, until).map((v, i) => i < begin ? 0 : as === "light" ? Math.round(v / 40) : v);
const tokens = sum(days), scale = tokens / M / D.total, used = days.filter(Boolean).length, months = Array.from({ length: 12 }, (_, m) => sum(days.filter((_, i) => D.days[i].m === m)));
// Shares of each month follow the sample's; the totals follow the days.
const spread = (rows, whole) => { const t = rows.map((r) => r.months.map((v, m) => { const all = sum(rows.map((x) => x.months[m])); return all ? Math.round(v / all * whole[m]) : 0; })); return rows.map((r, i) => ({ ...r, months: t[i], tokens: sum(t[i]) })); };
const models = spread(D.models.map((x, i) => ({ name: x.name, mark: ["claude", "openai", "claude", "openai", "zai"][i], months: x.months, days: Math.min(used, x.used), cost: x.cost * scale })), months);
tools = spread(tools, months).filter((x) => x.tokens).map((x) => ({ ...x, days: tools.length === 1 ? used : Math.min(used, x.days) }));
let streak = 0, run = 0; for (const v of days) streak = Math.max(streak, run = v ? run + 1 : 0);
const best = days.indexOf(Math.max(...days)), reach = (goal) => { let s = 0; return days.findIndex((v) => (s += v) >= goal); };
const stops = [{ kind: "first", at: days.findIndex(Boolean), name: "pulse" }, { kind: "tokens", at: reach(100 * M), count: 100 * M }, { kind: "model", at: at(3, 12), name: "GPT-5.6 Sol", month: 4 }, { kind: "tokens", at: reach(1000 * M), count: 1000 * M }, { kind: "sessions", at: at(5, 21), count: 1000 }, { kind: "longest", at: at(8, 13), name: "agent-lab", count: 21 * M }, { kind: "tokens", at: reach(5000 * M), count: 5000 * M }];
const light = as === "light", plain = as === "plain";
globalThis.PULSE_YEAR = {
  language: ask.get("lang") ?? "zh-Hans", year: 2026, length: 365, until, begin, tokens, days, before: light || plain ? null : { tokens: D.before * M, days: 365, change: tokens / until / (D.before * M / 365) - 1 },
  parts: plain ? null : Object.fromEntries(["read", "write", "fresh", "output"].map((k, i) => [k, Math.round(D.parts[i][1] / 6800 * tokens)])), sessions: Math.round(D.sessions * (light ? .06 : scale)), usualSessions: 10, streak,
  best: { at: best, tokens: days[best], sessions: 27, hour: plain ? null : 22, cost: 74 * days[best] / 51e6, model: models[0].name, modelShare: .62, project: "pulse" },
  busiest: [...days.keys()].filter((i) => i >= 241 && days[i]).sort((a, b) => days[b] - days[a]).slice(0, 10).map((i) => ({ at: i, hours: [30, 21, 12, 5, 0, 0, 0, 3, 12, 26, 37, 44, 31, 28, 40, 46, 43, 36, 27, 34, 45, 62, 68, 63].map((v) => Math.round(v / 783 * days[i])) })),
  hours: plain ? null : D.hours.map((v) => v * M), persona: plain ? null : ask.get("persona") ?? "nightOwl", models: light ? models.slice(0, 1) : models, modelCount: light ? 1 : 7, leaders: months.map((v, m) => { const x = models.reduce((a, b) => b.months[m] > a.months[m] ? b : a); return v ? { name: x.name, mark: x.mark, tokens: x.months[m] } : null; }), tools: light ? tools.slice(0, 1) : tools, together: tools.length > 1 ? 131 : 0,
  late: plain ? null : { nights: light ? 4 : 112, top: [[at(6, 18), 1717, 21 * 60 + 1, 12.4, 9], [at(11, 4), 1672, 1200, 9, 4], [at(9, 25), 1641, 1200, 8, 4], [at(7, 9), 1618, 1200, 7, 4]].map(([day, minute, from, v, sessions]) => ({ at: day, minute, from, tokens: v * M, sessions })).slice(0, light ? 1 : 4) },
  projects: D.projects.slice(0, light ? 1 : plain ? 3 : 5).map((x) => ({ name: x.name, tokens: Math.round(x.share / 100 * tokens), sessions: x.sessions, days: Math.min(used, x.used) })), projectCount: light ? 1 : plain ? 3 : 17, projectTokens: tokens,
  cost: D.cost * scale, costIsPartial: plain, saved: plain ? null : 3120 * scale, cacheHit: plain ? null : .89, paid: light || plain ? null : D.paid * until / 365,
  milestones: light ? stops.slice(0, 1) : plain ? stops.filter((_, i) => [0, 2, 3, 5].includes(i)) : stops.filter((x) => x.at >= 0), holidays: HOLIDAYS.filter(([, d]) => days[d]).map(([name, d]) => ({ name, at: d })),
};
