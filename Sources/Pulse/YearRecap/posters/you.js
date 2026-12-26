// The one page that is only for this reader: which of their year's facts it is about. Nothing here is drawn or guessed:
// every fact comes from the days and the tools of the year, and a reader whom no rule fits has no such page.
import * as D from "../shared/data.js";
const used = (days) => days.filter((x) => x.tokens).length;
/** The days the records cover: one before them, or still to come, is not a day off. */
const days = D.days.slice(D.begin, D.until);

/** From the rarest to the commonest; the first that fits is the page. Each returns its facts, or null. */
const RULES = {
  /** Nine weekends in ten without any work, by somebody who does work in the week. A weekend counts when both its days are covered. */
  weekend() {
    const all = days.filter((x, i) => x.weekday === 5 && days[i + 1]), free = all.filter((x) => !x.tokens && !D.days[x.at + 1].tokens).length, week = used(days.filter((x) => x.weekday < 5));
    return all.length >= 26 && week >= 60 && free >= all.length * .9 ? { all: all.length, free, week } : null;
  },
  /** Two weeks or more without a day of use, with use on both sides. */
  back() {
    let best = null, from = null;
    for (const x of days) { if (!x.tokens) continue; const quiet = from ? x.at - from.at - 1 : 0; if (quiet >= 14 && quiet > (best?.quiet ?? 0)) best = { quiet, left: from, returned: x }; from = x; }
    return best && { ...best, after: used(D.days.slice(best.returned.at)) };
  },
  holiday() { const first = D.holidays[0]; return first ? { name: first.name, day: D.days[first.at] } : null; },
  /** One tool all year, in at least six months of it. */
  one() { const months = D.months.map(Boolean); return D.tools.length === 1 && months.filter(Boolean).length >= 6 ? { tool: D.tools[0], months, used: D.active } : null; },
};
export const you = (() => { for (const [kind, rule] of Object.entries(RULES)) { const facts = rule(); if (facts) return { kind, ...facts }; } return null; })();
