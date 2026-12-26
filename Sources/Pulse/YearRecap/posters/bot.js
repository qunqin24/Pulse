// The robot on the last page: a figure, a coat and a colour drawn by lot, and one time in five an egg, more often after some without. eggs.js draws them.
import { LIME, WHITE } from "../shared/ink.js";

/** `RobotFigures.all` in the app. Their names, and the eggs', are in the word tables. */
export const FIGURES = ["controller", "barbell", "mug", "lightbulb", "chat", "sprout", "watering-can", "book", "brain", "bull", "bunny", "camera", "cat", "cloud", "egg", "ghost", "magnifier", "paint-brush", "palette", "rocket", "shield", "star", "witch-hat"];
/** Each stands out on lime and on white, and shows dark eyes; white itself turns lime on the white disc. */
export const COLORS = [WHITE, "#ff5a3c", "#ff6fb5", "#7a5cff", "#2b6bff", "#00a58e", "#ff8a1f"];
/** The eggs, 20% of first showings between them. `odds` is what the card shows, so a change here changes the card;
    the word tables also say one in ten and one in a hundred in words, to be changed by hand. `at`: its cues, in seconds of the page. */
export const EGGS = { pixel: { odds: .1, at: [3.7] }, glow: { odds: .06, at: [3.7] }, gold: { odds: .03, at: [3.7, 4.5] }, rainbow: { odds: .01, at: [3.7, 4.2, 4.8] } };
/** The chance of any egg after 0, 1, 2… showings in a row without one; the fifth always has one. Only the two common eggs
    grow, in their own proportion: gold and rainbow stay as rare as their cards say. It is counted while the window is open. */
export const CHANCE = [.2, .3, .45, .65, 1];
let misses = 0;
/** Some eggs turn into a rarer one in front of the reader: the chance of each, once, after its card has been read. Nothing gives it away before. */
export const TURNS = { pixel: { gold: .1, rainbow: .05 }, glow: { gold: .1, rainbow: .05 }, gold: { rainbow: .15 } };
/** And a rainbow, however it was come by, may lose its colours again: `faded`, a plain robot with the rainbow left along its edge. */
export const FALL = .2;
/** When the first and the second change come, in seconds of the page. */
export const TURN = [6.2, 9.2];

/** What this showing drew. `egg` is what it is at the moment, a key of EGGS or null; `first` is what it came as, and `turns` what it changes into after that, in order. */
export const drawn = { figure: "mug", color: WHITE, material: "flat", egg: null, first: null, turns: [] };
let clock = 0;
/** Tells what `egg` is at `t` on the last page. After that page it has always turned. */
export const settle = (t) => { clock = t; if (drawn.turns.length) drawn.egg = now().egg; };
/** What it is, since when, and what it was before; `next` while it is about to change, `left` seconds away. */
export const now = () => {
  const past = drawn.turns.filter((_, n) => clock >= TURN[n]).length, next = drawn.turns[past], left = TURN[past] - clock;
  return { egg: past ? drawn.turns[past - 1] : drawn.first, from: past ? drawn.turns[past - 2] ?? drawn.first : null, ago: past ? clock - TURN[past - 1] : null, next: next && left < .9 ? next : null, left };
};

/** The moment nearest to `t` at which nothing is changing, for a picture of the page: before a change that has begun, or after one that is still settling. */
export const steady = (t) => { settle(t); const { ago, next, left } = now(); return next ? t + left - .95 : ago !== null && ago < 1.6 ? t - ago + 1.6 : t; };

const any = (list) => list[Math.floor(Math.random() * list.length)];
const RARE = EGGS.gold.odds + EGGS.rainbow.odds, COMMON = EGGS.pixel.odds + EGGS.glow.odds;
const oddsOf = (key, after) => key === "pixel" || key === "glow" ? EGGS[key].odds / COMMON * (CHANCE[after] - RARE) : EGGS[key].odds;
const egg = () => { let r = Math.random(); const after = misses; misses = 0; for (const key in EGGS) if ((r -= oddsOf(key, after)) < 0 || after === CHANCE.length - 1 && key === "rainbow") return key; misses = after + 1; return null; };
const turn = (from) => { let r = Math.random(); for (const [key, odds] of Object.entries(TURNS[from] ?? {})) if ((r -= odds) < 0) return key; return null; };
/** Draws again, never the same robot twice running. `?bot=` with an egg's key, or with `ghost,2b6bff,fluffy`, fixes the outcome; `pixel,rainbow,faded` turns one into the next. */
export function draw() {
  pokes.length = 0;
  const fixed = new URLSearchParams(location.search).get("bot")?.split(",") ?? [], before = `${drawn.figure}${drawn.color}`;
  do Object.assign(drawn, { figure: any(FIGURES), color: any(COLORS), material: any(["flat", "fluffy"]) });
  while (`${drawn.figure}${drawn.color}` === before);
  if (!fixed.length) { drawn.egg = drawn.first = egg(); drawn.turns = [turn(drawn.egg)].filter(Boolean); if ((drawn.turns[0] ?? drawn.egg) === "rainbow" && Math.random() < FALL) drawn.turns.push("faded"); return; }
  const eggs = fixed.filter((word) => word in EGGS || word === "faded"); drawn.egg = drawn.first = eggs[0] ?? null; drawn.turns = eggs.slice(1, 3);
  for (const word of fixed) {
    if (FIGURES.includes(word)) drawn.figure = word;
    if (/^[0-9a-f]{6}$/i.test(word)) drawn.color = `#${word}`;
    if (word === "flat" || word === "fluffy") drawn.material = word;
  }
}
/** How many showings one figure of this egg takes on average, the growing chance and the turning counted in. */
export const once = (key) => { let reach = 1, showings = 0, seen = 0; const kind = key === "faded" ? "rainbow" : key, here = (after) => (key === "faded" ? FALL : 1) * Object.entries(TURNS).reduce((sum, [from, to]) => sum + oddsOf(from, after) * (to[kind] ?? 0), oddsOf(kind, after)); CHANCE.forEach((any, after) => { showings += reach; seen += reach * here(after); reach *= 1 - any; }); return Math.round(FIGURES.length * showings / seen); };

/** The colour to give the renderer. Gold and rainbow are painted over a white robot, so its eyes stay dark. */
export const coat = (theme) => drawn.egg === "gold" || drawn.egg === "rainbow" ? WHITE : drawn.egg === "glow" || drawn.color === WHITE && theme === 1 && (!drawn.egg || drawn.egg === "faded") ? LIME : drawn.color;

/** Taps on the robot: when, on the page's clock and on the real one. */
export const pokes = [];
/** A moment of calm sets off the spin again; the other two turn it into dots, then an exclamation mark. */
const FACES = [["idle", 200], ["refreshing", 1400], ["spent", 1400]];
export const poke = (t) => { pokes.push({ t, now: performance.now() }); };
/** What the last tap made of it. Then it is happy again, which spins it. */
export const mood = () => { const last = pokes.at(-1), [face, long] = FACES[(pokes.length + 2) % 3]; return last && performance.now() - last.now < long ? face : "reset"; };
export const touches = (x, y) => Math.hypot(x - 540, y - 510) < 330;
