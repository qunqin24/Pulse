// The two questions put to the reader just before a figure is shown. Neither answer appears on an earlier page.
import { late, multiple } from "../shared/data.js";
import { T, clock, trim } from "../shared/words.js";
/** The answer among two that could be true, in the order of their size. */
const among = (truth, others, say) => { const list = [truth, ...others].sort((a, b) => a - b); return { options: list.map(say), right: list.indexOf(truth) }; };
/** Two wrong answers: both below the right one, one on either side, or both above. Which of the three is drawn anew for each playing, so its place gives nothing away. Two below are always possible, also for an answer beyond `most`. */
const around = (step, far, near, most = Infinity) => {
  const pairs = [[step(-far), step(-near)], [step(-far), step(near)], [step(near), step(far)]].filter((pair, i) => i === 0 || pair.every((v) => v <= most));
  return pairs[Math.floor(Math.random() * pairs.length)];
};
const minute = late?.top[0].minute, times = multiple && +trim(multiple, 1);
/** A pair of wrong answers for each question. Called once for every playing. */
export function deal() {
  // Nobody's evening is guessed to have ended after 5:50 in the morning.
  if (late) Object.assign(asks[5], among(minute, around((k) => minute + k, 137, 73, 29 * 60 + 50), clock));
  if (multiple) Object.assign(asks[10], among(times, around((k) => +trim(multiple * (k < 0 ? 1 / (1 - k) : 1 + k), 1), .47, .18), T.multiple));
}
export const asks = {
  // `at` is in the page's own seconds, with no cue in the score for .12 s after it.
  ...late && { 5: { at: .66, top: 1385, question: T.askLate } },
  ...multiple && { 10: { at: 1, top: 1000, question: T.askBack } },
};
/** What the reader chose this time, by page. A question left unanswered has no entry. */
export const picks = {};
export const isRight = (page) => picks[page] === asks[page].right;
export const tally = () => { const made = Object.keys(picks); return { made: made.length, right: made.filter(isRight).length }; };
