// The reader's year. `PULSE_YEAR` is the app's YearStory (Usage/YearStory.swift), set before this module runs;
// the prototype server sets a made-up one. Nothing here is guessed: what the app does not know is null, and stays null.
const Y = globalThis.PULSE_YEAR;
export const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const sum = (list) => list.reduce((a, b) => a + b, 0);

export const { year, length, until, begin, tokens: total, sessions, usualSessions, streak, hours, persona, late, together, projectCount, projectTokens, modelCount, before, parts, cost, costIsPartial, saved, cacheHit, paid, milestones, holidays } = Y;
/** Whether the year is still running, and the days of it the records cover. */
export const running = until < length, observed = until - begin;
export const days = Array.from({ length }, (_, at) => { const date = new Date(year, 0, 1 + at, 12); return { at, m: date.getMonth(), d: date.getDate(), weekday: (date.getDay() + 6) % 7, tokens: Y.days[at] ?? 0 }; });
export const day = (m, d) => days.find((x) => x.m === m - 1 && x.d === d);
export const active = days.filter((x) => x.tokens).length;
export const best = Object.assign(days[Y.best.at], { sessions: Y.best.sessions, hour: Y.best.hour, cost: Y.best.cost, model: Y.best.model, share: Y.best.modelShare, project: Y.best.project });
export const months = Array.from({ length: 12 }, (_, m) => sum(days.filter((x) => x.m === m).map((x) => x.tokens)));
/** Tokens on an average Monday, Tuesday…, of the days the records cover. */
export const weekdays = Array.from({ length: 7 }, (_, w) => { const own = days.slice(begin, until).filter((x) => x.weekday === w); return own.length ? sum(own.map((x) => x.tokens)) / own.length : 0; });
export const reached = (goal) => { let so = 0; return days.find((x) => (so += x.tokens) >= goal); };

const row = (x) => ({ ...x, share: x.tokens / total, top: x.months?.indexOf(Math.max(...x.months)), short: x.name.replace(/^Claude (?=\S)/, "") });
export const models = Y.models.map(row), tools = Y.tools.map(row), projects = Y.projects.map(row), listed = tools.slice(0, 4);
/** The model that did most of each month, out of all of them and not only the five in `models`, with its tokens in it; null for a month without use. */
export const leaders = Y.leaders.map((x) => x && row(x));
const daily = hours ? sum(hours) : 0;
/** Share of the day's tokens by hour, and of its four quarters. */
export const hourly = hours?.map((v) => v / daily), quarters = hourly && [0, 6, 12, 18].map((h) => sum(hourly.slice(h, h + 6)));
export const peak = hours ? hours.indexOf(Math.max(...hours)) : null;
/** The four hours in a row that hold most: `Recap.busiestHours`. */
export const core = hourly && hourly.map((_, from) => ({ from, to: (from + 4) % 24, share: sum([0, 1, 2, 3].map((k) => hourly[(from + k) % 24])) })).reduce((a, b) => b.share > a.share + 1e-9 ? b : a);
export const inCore = (h) => !!core && (h - core.from + 24) % 24 < 4;
/** How many times over the subscription came back. */
export const multiple = paid && cost ? cost / paid : null;

/** Which of the twelve pages this year has enough for. The first two, the barcode and the last always do. */
export const HAS = [true, true, true, leaders.some(Boolean) && months.filter(Boolean).length > 1, !!hours, !!late && late.top[0].minute >= 23 * 60, models.length > 1, tools.length > 1, projects.length > 1, milestones.length > 3, multiple >= 1.5, true];
