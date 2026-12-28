import { Robot } from "../robots/robots.js";
import { tell, Score } from "../shared/story.js";
import { use, page, clip, g, span, out5 } from "../shared/ink.js";
import { posters, masks, LEAD, dayAt, dots } from "./posters.js";
import { cues, thick, bar, BPM, sounds } from "./score.js";
import { HAS, year as YEAR } from "../shared/data.js";
import { T } from "../shared/words.js";
import { SPECIAL } from "./special.js";
import { drawn, draw as drawLot, coat, mood, poke, pokes, touches, settle, now, steady } from "./bot.js";
import { asks, picks, deal } from "./asks.js";
import { letterbox } from "./letter/letter.js";
import { finale, gather, LANDS, COUNT, PRINT, SETTLED } from "./finale.js";

const bot = document.getElementById("bot"), view = page("view");
// The pages this year has enough for. Everything about a page is kept under its own number, `ORDER[i]` for the i-th shown; the hidden ending is one more.
const ORDER = [...posters.keys()].filter((k) => k === SPECIAL || HAS[SPECIAL >= 0 && k > SPECIAL ? k - 1 : k]), last = ORDER.length - 1; ORDER.push(posters.length);
const shown = ORDER.slice(0, -1).map((k) => posters[k]), number = (k) => ORDER[k] ?? k, place = (table) => new Proxy(table, { get: (o, k) => o[number(k)], set: (o, k, v) => { o[number(k)] = v; return true; } });
drawLot(); deal();
const robot = new Robot(bot, { figure: drawn.figure, color: coat(0), material: drawn.material, room: 1.4, mood: "idle", moves: false });
let before = 0;
/** With reduced motion the last page stands still while a second change would be under way: it is shown as it is once that is over. */
const CALM = matchMedia("(prefers-reduced-motion: reduce)").matches ? 3 : 0;
// The letter: an envelope in the corner of the last page, and a button under the group photo.
const envelope = Object.assign(document.createElement("button"), { id: "envelope", innerHTML: `<svg viewBox="0 0 180 124" aria-hidden="true"><rect x="5" y="5" width="170" height="114" rx="12" fill="#f5f5f1" stroke="#1b1b1e" stroke-width="8"/><path d="m8 12 82 62 82-62" fill="none" stroke="#1b1b1e" stroke-width="8" stroke-linejoin="round"/><circle cx="90" cy="72" r="19" fill="#c8f03c" stroke="#1b1b1e" stroke-width="7"/></svg><span>${T.letter}</span>` });

const hint = Object.assign(document.createElement("span"), { className: "hint", textContent: T.mayDraw });

use(view);
/** What is up as a picture, without the buttons: put on the clipboard by the app, or by the browser itself. The last page is drawn once more, standing still; the group photo already does. */
function keep(theme, say) {
  const { t, index } = demo.state; if (index <= last) { const at = steady(t); settle(at + CALM); g.setTransform(1, 0, 0, 1, 0, 0); g.globalAlpha = 1; g.save(); posters.at(-1).draw(at + LEAD.at(-1), { theme, bot, still: true }); g.restore(); }
  const picture = view.canvas.toDataURL("image/png"), app = globalThis.webkit?.messageHandlers?.yearRecap;
  if (app) app.postMessage({ act: "image", picture: picture.slice(picture.indexOf(",") + 1) }).then((done) => say(done ? T.copied : T.failed), () => say(T.failed));
  else navigator.clipboard.write([new ClipboardItem({ "image/png": new Promise((done) => view.canvas.toBlob(done)) })]).then(() => say(T.copied), () => say(T.failed));
}
const control = tell({
  // The hidden ending is one page more, which only staying on the last one opens.
  times: [...shown.map((p) => p.time), 12], bars: [...shown.map((p) => p.bar), (t) => t < LANDS || t > PRINT ? "#ffffff" : "#1b1b1e"], encore: { after: 10, settle: SETTLED }, plates: shown.map((p) => p.plate), settle: 5,
  score: new Score({ cues: ORDER.map((k) => cues[k]), thick: (i, t) => thick(ORDER[i], t), bar, bpm: BPM }), asks: place(asks), picks: place(picks), sounds: Object.fromEntries(Object.entries(sounds).map(([k, f]) => [k, (b, i, ...rest) => f(b, ORDER[i], ...rest)])), share: (theme, say) => keep(theme, say),
  // Once the scan is done, a hold on the bars reads them.
  scrubs: { 2: { from: 3.2, hit: (x, y) => y > 420 && y < 1420, step: (x) => dayAt(x).at } },
  tap(i, x, y, t) { if (i !== last || t < 3.6 || !touches(x, y)) return null; poke(t); return sounds.poke; },
  // A page that fails leaves no clip or scale behind for the ones after it, and the story goes on without it.
  paint(...now) { try { paint(...now); } catch (error) { g.reset?.(); reportError(error); } },
});
function paint(i, t, state) {
  // A replay draws a new robot. It holds still, drawn once, until its page is near, and cheers when it is shown.
  envelope.classList.toggle("on", i === last && t > 7); hint.classList.toggle("on", !drawn.egg && (i === last && t > 6 || i > last && t > SETTLED));
  if (i === 0 && before >= last) { drawLot(); deal(); }
  const left = before > last && i <= last; before = i;
  // The last page has a clock of its own, also while the next one covers it. Taps belong to one showing of it.
  const clock = (i === last ? t : i > last || state.came === last ? state.left + t : 0) + CALM; settle(clock); if (i === last && t < 3) pokes.length = 0;
  // The others are made once the last page has come to rest: making them costs a frame or two. Left before the picture is taken, they stop.
  if (state.linger > .5 || i > last || left) gather(i > last ? t : 0);
  const over = i > last;
  // It holds still while it turns, so that it spins once more as what it has become.
  const { egg, ago, next } = now(), startled = egg === "faded" && ago > .1 && ago < 1.2;
  Object.assign(robot, { figure: drawn.figure, color: coat(state.theme), material: drawn.material, moves: i >= last - 1, mood: over && t > COUNT ? "smiling" : i === last && t >= 3 && !next && state.linger < 7 ? startled ? "spent" : mood() : "idle" });
  g.setTransform(1, 0, 0, 1, 0, 0); g.globalAlpha = 1;
  const waits = Object.fromEntries(ORDER.map((k, at) => [k, state.waits[at]])), draw = (i, at) => { const k = ORDER[i]; if (i === last) settle(at + CALM); g.save(); posters[k].draw(at + LEAD[k], { ...state, waits, bot, idle: k ? 0 : state.idle }); g.restore(); settle(clock); };
  if (over) { finale(t, { bot, dots, q: state.left - 3 + t, under: () => draw(last, state.left + t) }); return; }
  const p = i ? out5(span(t, 0, .45)) : 1;
  if (p < 1) { draw(state.came, state.left + t); clip(() => masks[ORDER[i]](p), () => draw(i, t)); } else draw(i, t);
}
demo.last = last;
// Playing it again draws another robot, and one in five is an egg: said on the button, unless this one was.
document.querySelector('#actions [data-act="replay"]').append(hint);
// The letter is about 2026, the year Pulse began. Another year's story goes without it.
if (YEAR === 2026) {
  const letter = letterbox(control), again = Object.assign(document.createElement("button"), { textContent: T.letter });
  again.dataset.act = "letter"; document.querySelector('#actions [data-act="share"]').after(again); control.stage.append(envelope);
  for (const button of [envelope, again]) button.addEventListener("click", () => { button.blur(); letter.open(); });
  // `?letter=5` opens it there, to look at one sheet again and again.
  const sheet = +new URLSearchParams(location.search).get("letter"); if (sheet) document.getElementById("start").addEventListener("click", () => letter.open(sheet - 1));
  demo.letter = letter;
}
