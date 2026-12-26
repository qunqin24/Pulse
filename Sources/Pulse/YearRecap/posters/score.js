// Cues use the same clock as posters.js. Only picture cues move with LEAD.
// The silent entries keep the original downbeats on the playback clock.
import * as D from "../shared/data.js";
import { BILLS, CALLS, LEAD } from "./posters.js";
import { note } from "../shared/sound.js";
import { foley } from "./foley.js";
import { drawn, pokes, EGGS, TURN } from "./bot.js";
import { picks, isRight } from "./asks.js";
import { SPECIAL, ROCKETS, WAKES, CELLS, LIFTS, LIES, LIGHTS, GROWS, MONTH } from "./special.js";
import { you } from "./you.js";
import { ARRIVALS, LEAP, LANDS, LOOSE, STAR, COUNT, SHUTTER, PRINT } from "./finale.js";

export const BPM = 120, cues = [...LEAD, 0].map(() => [[0, null]]);
const LAST = LEAD.length - 1, HIDDEN = LAST + 1;
cues[LAST].push([3, null]);

function add(page, time, play) {
  const at = time - (LEAD[page] ?? 0);
  if (at < 0) throw new RangeError(`Cue before poster ${page} appears`);
  cues[page].push([at, (b, w) => play(foley(b, page, w, at === 0), w)]);
}

// Inverse of the artwork's inout easing: place a sound at a distance
// travelled, so the teeth get closer together when the scan speeds up.
const travel = p => p < .5 ? Math.cbrt(p / 4) : 1 - Math.cbrt((1 - p) / 4);

// 0 · A split-flap display. The four flips open into one receding wall.
for (let k = 0; k < 4; k++) {
  const side = k % 2 ? .38 : -.38;
  add(0, k * .5, (f, t) => {
    f.sheet(t, .18, .88, side, -side);
    f.latch(t + .108, 1.14, -side, 1 + k * .09);
  });
}
add(0, 2, (f, t) => {
  f.rub(t, 1.36, .49, 270, 1320, -.35, .35, .49, .16);
  f.rub(t + .16, 1.22, .36, 880, 180, .45, -.4, .45, .28);
});
for (let k = 1; k <= 9; k++) {
  add(0, 2 + 1.3 * travel(k / 10), (f, t) => f.latch(t, .8 - k * .04, (k % 2 ? 1 : -1) * k / 15, 1.42 - k * .08));
}
add(0, 3.5, (f, t) => f.press(t, .96));
add(0, 3.76, (f, t) => f.sheet(t, .51, .78, -.57, .57));
add(0, 4.31, (f, t) => f.latch(t, 1.1, .34, 1.3));

// 1 · The 68 stamp sends two softened impressions out to the edges.
add(1, 0, (f, t) => f.rub(t, .24, .53, 230, 1480, 0, 0, .73));
add(1, .24, (f, t) => {
  f.press(t, 1.21, 0, 1.17);
  f.mode(t + .094, 145, .38, .118, -.36, .22);
  f.mode(t + .198, 146, .46, .077, .48, .18);
});
add(1, 1.16, (f, t) => { f.latch(t, 1.2, .45, 1.31); f.foil(t, .86, .45); });
add(1, 1.5, (f, t) => f.sheet(t, .27, .72, -.6, .24));
add(1, 3.03, (f, t) => f.rub(t, .65, .39, 195, 930, 0, -.22, .48));
add(1, 3.87, (f, t) => f.mode(t, 313, .21, .19, -.46, .38));
add(1, 4.17, (f, t) => f.mode(t, 178, .32, .28, -.16, .45));
add(1, 4.66, (f, t) => f.press(t, .74, .37, .8));
add(1, 5, (f, t) => f.sheet(t, .57, .57, -.62, .55));

// 2 · The scanner passes the middle of each month, then the lens closes in.
add(2, .5, (f, t) => f.sheet(t, .21, .91, -.64, .61, 1));
add(2, 1, (f, t) => f.rub(t, 2.6, .25, 470, 1680, -.67, .67, .51, .72));
add(2, 1.16, (f, t) => f.press(t, .66, -.35, .88));
// Weights as the pages draw them, against the year's own heaviest: a month to 840, an hour to 1, a weekday to 25.
const MONTHS = D.months.map((v) => v / Math.max(...D.months) * 840), HOURS = D.hours?.map((v) => v / Math.max(...D.hours)) ?? [], WEEK = D.weekdays.map((v) => v / Math.max(...D.weekdays) * 25);
MONTHS.forEach((v, m) => {
  const x = D.day(m + 1, 15).at / D.length;
  add(2, 1 + 2.6 * travel(x), (f, t) => f.latch(t, .43 + v / 2300, x * 1.3 - .65, .84));
});
add(2, 3.6, (f, t) => f.latch(t, 1.08, .62, 1.34));
add(2, 4.6, (f, t) => {
  f.rub(t, 1.15, .41, 1700, 164, .32, 0, .55);
  f.rub(t + .33, .78, .26, 320, 1050, -.4, 0, .38, .58);
});
add(2, 5.86, (f, t) => f.latch(t, 1, -.28));
add(2, 6.16, (f, t) => f.press(t, .91));

// 3 · Twelve tiles seating in a tray. Larger tiles have a lower resonance.
add(3, .5, (f, t) => f.rub(t, .27, .21, 2100, 460, -.5, .4, .3, .8));
MONTHS.forEach((v, m) => {
  const pan = (m % 3 - 1) * .45;
  add(3, .75 + m * .16, (f, t) => {
    f.sheet(t, .14, .4, pan * .7, pan);
    f.latch(t + .117, m % 3 === 2 ? .94 : .69, pan, .68 + v / 1000);
  });
});
add(3, 3.2, (f, t) => f.sheet(t, .32, .55, -.52, .28));

// 4 · A moving print head. Quiet hours are almost inaudible.
add(4, .5, (f, t) => f.sheet(t, .25, .79, -.65, .54));
HOURS.forEach((width, h) => {
  if (!h) return; // The first bar is already on screen.
  add(4, .46 + h * .1, (f, t) => {
    f.mode(t, 418 - width * 253, .098 + width * .09, .06 + width * .18, 0, .28);
    f.rub(t, .049, .09 + width * .16, 1370, 490, -width * .4, width * .4, .13, .51);
  });
});
add(4, 3.75, (f, t) => f.sheet(t, .34, .64, -.35, .43));
add(4, 4.16, (f, t) => f.press(t, .89, .34));
WEEK.forEach((v, k) => add(4, 5.67 + .08 * k, (f, t) => {
  f.mode(t, 566 - v * 10, .15, v === 25 ? .18 : .077, (k - 3) * .17, .4);
}));

// 5 · The room goes dark. A shutter opens, the clock winds, then catches.
add(5, 0, (f, t) => {
  f.rub(t, .67, .61, 740, 138, 0, 0, .24);
  f.mode(t + .13, 112, 1.02, .25, 0, .24);
});
add(5, .25, (f, t) => f.rub(t, .6, .27, 380, 1320, -.26, .26, .45, .23));
add(5, .8, (f, t) => {
  f.rub(t, 2.17, .44, 147, 344, -.18, .18, .49, .15);
  f.rub(t + .47, 1.48, .15, 1740, 320, .27, -.17, .41, .64);
});
for (let k = 1; k < 20; k++) {
  const side = k % 2 ? 1 : -1;
  add(5, .8 + 2.2 * travel(k / 20), (f, t) => f.latch(t, .57, side * .14, 1.27 + side * .13));
}
for (const blink of [1.2, 2.1, 2.7, 5.2]) {
  add(5, blink - .14, (f, t) => {
    f.rub(t, .15, .26, 1800, 460, -.1, 0, .57);
    f.rub(t + .16, .13, .15, 530, 1280, 0, .1, .26);
  });
}
add(5, 3, (f, t) => { f.press(t, .85, 0, 1.31); f.foil(t, .55); });
add(5, 4.5, (f, t) => f.sheet(t, .36, .63, -.54, .52));

// 6 · The hub rotates by 7 radians with cubic ease-out. Each notch clears
// the pawl at its actual angle, slowing to a single stop at three seconds.
add(6, .5, (f, t) => f.rub(t, .29, .43, 260, 1230, 0, 0, .33));
add(6, .8, (f, t) => {
  f.mode(t, 204, .26, .21, 0, .45);
  f.rub(t, 2.2, .32, 1530, 173, -.32, .28, .19, .23);
});
for (let k = 1; k < 14; k++) {
  const q = k / 14;
  add(6, .8 + 2.2 * (1 - Math.cbrt(1 - q)), (f, t) => f.latch(t, .43 + q * .29, Math.sin(q * 7) * .36, .81 + q * .43));
}
add(6, 3, (f, t) => { f.press(t, .8); f.foil(t, .82); });
D.models.forEach((_, i) => add(6, 3.1 + i * .14, (f, t) => f.sheet(t, .23, .6 - i * .045, -.67, .13)));

// 7 · The four type blocks slide in from alternating sides. Their marks
// turn together, so the second gesture is a single four-part ratchet.
D.listed.forEach((tool, i) => {
  const side = i % 2 ? 1 : -1;
  add(7, .5 * (i + 1), (f, t) => {
    f.sheet(t, .195, 1 - i * .11, side * .64, 0);
    f.press(t + .2, .48 + tool.share / 1.12, -side * .13, 1.12 - i * .125);
  });
});
add(7, 3.6, (f, t) => f.rub(t, .68, .35, 200, 1100, 0, -.32, .48));
add(7, 4.1, (f, t) => f.rub(t, .81, .18, 1620, 380, -.5, -.29, .31, .25));
D.listed.forEach((_, i) => add(7, 4.16 + i * .077, (f, t) => f.latch(t, .88 - i * .09, -.43, 1.26 - i * .14)));
add(7, 5.2, (f, t) => f.rub(t, .76, .24, 680, 1900, -.31, .59, .52, 1));

// 8 · All five strips unspool left to right. The last strip is the widest.
D.projects.forEach((_, i) => add(8, .5 + i * .25, (f, t) => {
  f.sheet(t, .21, .76 + i * .08, -.61, .61, 1);
  f.rub(t + .012, .143, .166, 3720 - i * 310, 1040, -.55, .57, .34, 1);
  f.mode(t + .14, 268 - i * 24, .17, .118 + i * .018, .36, .32);
}));
add(8, 3.53, (f, t) => {
  f.rub(t, .85, .38, 380, 1270, .6, 0, .52, .65);
  f.rub(t, .85, .27, 1260, 237, -.6, 0, .57, .7);
});
add(8, 4.4, (f, t) => f.press(t, .84, 0, .95));

// 9 · Two wheels over a rail joint between stations. Only the terminus rings.
add(9, .5, (f, t) => f.rub(t, .36, .29, 1920, 570, .4, -.36, .22, .82));
CALLS.forEach((stop, i) => {
  const pan = [-.45, -.45, -.31, -.31, -.45, -.45, -.31][i];
  const start = i ? CALLS[i - 1] + .12 : .8;
  add(9, start, (f, t) => {
    f.rub(t, stop - start, .34, 210, 583, pan, pan * .68, .49, .32);
    f.mode(t + .24, 156, .18, .125, pan, .12);
    f.mode(t + .317, 162, .14, .086, pan, .12);
  });
  add(9, stop, (f, t) => {
    f.latch(t, 1, pan, 1.34);
    if (i === CALLS.length - 1) f.foil(t, 1.42, pan);
  });
});
add(9, 7, (f, t) => f.sheet(t, .32, .75, -.61, .56));

// 10 · One loose note, a growing stack, then the seal.
add(10, .5, (f, t) => f.rub(t, .23, .33, 930, 240, .23, -.21, .28, .53));
add(10, .8, (f, t) => f.sheet(t, .32, 1, .1, 0));
add(10, 1.7, (f, t) => f.sheet(t, .29, .69, 0, -.4));
for (let k = 0; k < BILLS.length; k++) {
  const pan = (k - 1.5) * .116;
  add(10, 2 + k * .5, (f, t) => {
    f.sheet(t, .26, .91, -pan, pan, .93);
    f.mode(t + .23, 226 - k * 23, .23, .17 + k * .026, pan, .31);
    f.rub(t + .24, .076, .23, 2410, 505, pan, pan, .09, .8);
  });
}
add(10, 4.5, (f, t) => f.rub(t, .16, .3, 360, 1860, 0, .37, .81));
add(10, 4.66, (f, t) => { f.press(t, 1.07, .31); f.foil(t, 1.15, .31); });
add(10, 5.2, (f, t) => f.sheet(t, .45, .59, -.57, .46));

// The last page · Three broad marker strokes. Close the press, leave a gap, then
// open the final impression wide around the band's downbeat.
[0, .75, 1.5].forEach((at, k) => {
  add(LAST, at, (f, t) => {
    f.sheet(t, .24, 1.08, [-.7, .7, 0][k], 0);
    f.press(t + .18, .88, 0, .88 + k * .12);
  });
  const side = k % 2 ? -.66 : .66; // The second stroke runs right to left.
  add(LAST, at + .42, (f, t) => {
    f.rub(t, .18, .53, 890 - k * 103, 1780, -side, side, .21, .83);
    f.rub(t, .155, .16, 3200, 2130, -side, side, .12, .7);
  });
});
add(LAST, 2.25, (f, t) => {
  f.rub(t, .28, .52, 1420, 175, 0, 0, .31);
  f.press(t + .19, .98, 0, 1.3);
});
add(LAST, 3, (f, t) => {
  f.press(t, 1.07, 0, 1.14);
  f.foil(t + .06, 1.24);
  for (const side of [-1, 1]) {
    f.rub(t, .94, .28, 970, 185, 0, side * .68, .15);
    f.rub(t + .09, 1.14, .058, 4150, 1260, side * .23, side * .71, .13, .58);
  }
});
add(LAST, 4.2, (f, t) => f.latch(t, .85, 0, 1.3));
// An egg goes off with its own sound, and only that egg.
const popper = (f, t, level) => { for (const side of [-1, 1]) {
  f.press(t + (side > 0 ? .03 : 0), .62 * level, side * .7, .7);
  f.rub(t + .02, .5, .3 * level, 2400, 5200, side * .7, side * .2, .06, .8);
} };
const EGG = {
  // A short run upwards, each note in two hard steps.
  pixel: (f, t) => [523, 659, 784, 1047, 1319].forEach((hz, k) => { f.mode(t + k * .075, hz, .1, .12, (k - 2) * .15); f.mode(t + k * .075, hz * 3, .05, .035, (k - 2) * .15); }),
  // The light comes up slowly, with the fireflies.
  glow: (f, t) => { [262, 392, 494, 659].forEach((hz, k) => f.mode(t + k * .16, hz, 1.6, .085, (k - 1.5) * .3)); f.rub(t, 1.1, .1, 500, 2600, -.4, .4, .6); },
  // The leaf comes down in glass and foil; then a long breath as the light crosses.
  gold: (f, t, k) => { if (k) { f.rub(t, 1.2, .16, 1800, 5200, -.8, .8, .4); f.foil(t + .5, .6, .5); } else { [1047, 1568, 2093, 2637].forEach((hz, n) => f.mode(t + n * .1, hz, 1.3, .045, (n - 1.5) * .35)); f.foil(t + .1, .9, 0); } },
  rainbow: (f, t, k) => { popper(f, t, 1); f.foil(t + .08, .8 + k * .15, (k - 1) * .4); },
};
for (const [key, { at }] of Object.entries(EGGS)) at.forEach((time, k) => add(LAST, time, (f, t) => { if (drawn.first === key) EGG[key](f, t, k); }));
// One that turns: the card cracks, a breath is drawn in, and it goes off again as the rarer one.
TURN.forEach((at, n) => {
  const up = (play) => (f, t) => { const to = drawn.turns[n]; if (to && to !== "faded") play(f, t, to); }, down = (play) => (f, t) => { if (drawn.turns[n] === "faded") play(f, t); };
  [.72, .5, .32, .18, .08].forEach((ago, k) => add(LAST, at - ago, up((f, t) => f.latch(t, .5 + k * .12, (k % 2 ? 1 : -1) * .3, 1.1 + k * .12))));
  add(LAST, at - .8, up((f, t) => f.rub(t, .78, .34, 260, 3200, 0, 0, .92, .5)));
  add(LAST, at, up((f, t) => { f.press(t, 1.2, 0, 1.2); f.foil(t + .04, 1.2); [523, 784, 1047, 1568].forEach((hz, k) => f.mode(t + .02 + k * .03, hz, 1, .06, (k - 1.5) * .3)); }));
  for (const key of ["gold", "rainbow"]) EGGS[key].at.forEach((time, k) => add(LAST, at + .12 + time - 3.7, up((f, t, to) => { if (to === key) EGG[key](f, t, k); })));
  // The rainbow lets go: the air runs out of it, the card swings on one nail and drops, and two notes shrug.
  add(LAST, at - .8, down((f, t) => f.rub(t, .8, .24, 2200, 240, 0, 0, .1, .5)));
  add(LAST, at, down((f, t) => { f.rub(t, .7, .3, 700, 130, 0, 0, .05, .4); f.latch(t + .02, .9, -.4, 1.4); }));
  add(LAST, at + .55, down((f, t) => f.rub(t, .4, .2, 900, 200, .2, .2, .3, .5)));
  add(LAST, at + 1.05, down((f, t) => { f.press(t, .7, .2, .8); [330, 262].forEach((hz, k) => f.mode(t + .15 + k * .22, hz, .4 + k * .3, .13, 0, .3)); }));
});

// The verdict on a guess, with the stamp. Silent when nothing was guessed.
for (const [page, at] of [[5, 3.38], [10, 5.08]]) add(page, at, (f, t) => {
  if (picks[page] == null) return;
  f.press(t, .6, .3, .8);
  if (!isRight(page)) { f.mode(t + .04, 196, .34, .13, .3, -.12); return; }
  [659, 988].forEach((hz, k) => f.mode(t + .05 + k * .1, hz, .5, .1, .3));
  f.foil(t + .15, .5, .3);
});

// One more · The hidden ending. A leap and a landing, a nail gives, the poster slides down the wall, and they come in on the beat, a step up at a time.
add(HIDDEN, .1, (f, t) => f.rub(t, .28, .16, 520, 240, 0, 0, .7, .5));
add(HIDDEN, LEAP, (f, t) => { f.mode(t, 330, .3, .2, 0, .8); f.rub(t, .55, .3, 420, 1900, 0, 0, .75); });
add(HIDDEN, LANDS, (f, t) => { f.press(t, 1.2, 0, 1.3); f.latch(t + .06, 1, -.5, .7); });
add(HIDDEN, LOOSE, (f, t) => { f.rub(t - .3, .3, .25, 300, 210, -.4, -.1, .3, .9); f.sheet(t, .55, 1, -.2, .2, .8); });
const STEPS = [262, 294, 330, 392, 440];
ARRIVALS.forEach(({ at, x }, k) => add(HIDDEN, at, (f, t) => { const pan = (x - 540) / 540 * .6; f.mode(t, STEPS[k % 5] * 2 ** Math.floor(k / 10), .22, .13, pan, .3); f.latch(t, .4, pan, 1.3); }));
add(HIDDEN, STAR - .3, (f, t) => f.rub(t, .28, .3, 300, 1500, 0, 0, .8));
add(HIDDEN, STAR, (f, t) => { f.press(t, 1); [523, 659, 784].forEach((hz, k) => f.mode(t + .03 + k * .04, hz, .7, .09, (k - 1) * .3)); });
for (let n = 0; n < 3; n++) add(HIDDEN, COUNT + n * .5, (f, t) => f.mode(t, 988, .12, .16));
add(HIDDEN, SHUTTER, (f, t) => { f.latch(t, 1.3, 0, .6); f.latch(t + .07, 1, 0, .8); f.rub(t + .02, .5, .22, 5200, 1800, 0, 0, .05); });
add(HIDDEN, PRINT + .1, (f, t) => { f.sheet(t, .3, .7, .4, 0); f.press(t + .3, .6, 0, .9); });
add(HIDDEN, PRINT + .75, (f, t) => { [784, 1047, 1319].forEach((hz, k) => f.mode(t + k * .09, hz, .8, .07, (k - 1) * .3)); f.foil(t + .2, .6); });

// The page that is only for this reader. One of these, or none.
const SPECIALS = {
  // A whistle up and a soft burst for each rocket, on the beat; the robot lands before the first.
  holiday() {
    add(SPECIAL, 1.36, (f, t) => f.press(t, .8, 0, 1.2));
    ROCKETS.forEach(([at, x], n) => { const pan = (x - 540) / 540 * .7;
      add(SPECIAL, at - .55, (f, t) => f.rub(t, .5, .1, 700, 2600, pan, pan, .8));
      add(SPECIAL, at, (f, t) => { f.press(t, .5, pan, 1.5); f.rub(t + .02, .9, .2, 2600, 500, pan, pan, .05, .8); [523, 659, 784].forEach((hz, k) => f.mode(t + .04 + k * .05, hz * (n % 3 === 2 ? 1.5 : 1), .8, .045, pan)); }); });
  },
  // Ticks that slow the breath down, a snore or two; then a bell of a chord, and the band comes in.
  back() {
    for (const { at, column, empty } of CELLS) add(SPECIAL, at + .04, (f, t) => f.latch(t, empty ? .34 : .6, (column - 3) * .15, empty ? 1.2 : 1 - column * .03));
    add(SPECIAL, 1.94, (f, t) => f.press(t, .5, 0, 1.4)); for (const at of [2.3, 3.2]) add(SPECIAL, at, (f, t) => f.rub(t, .7, .09, 180, 320, 0, .2, .6, .5));
    add(SPECIAL, WAKES, (f, t) => { f.press(t, 1, 0, .9); [523, 659, 784, 1047].forEach((hz, k) => f.mode(t + k * .06, hz, 1.1, .08, (k - 1.5) * .25)); });
    add(SPECIAL, WAKES + .1, (f, t) => f.rub(t, .6, .35, 300, 1500, 0, 0, .7)); add(SPECIAL, WAKES + 1.1, (f, t) => f.press(t, .9, .2, 1));
    add(SPECIAL, WAKES + 1.9, (f, t) => f.sheet(t, .4, .6, -.5, .5));
  },
  weekend() {
    add(SPECIAL, .8, (f, t) => f.rub(t, 1.1, .2, 500, 1700, -.6, .6, .5, .7)); add(SPECIAL, LIFTS, (f, t) => f.rub(t, 1.2, .26, 1700, 300, -.4, .1, .35, .4));
    add(SPECIAL, LIFTS + .5, (f, t) => { f.latch(t, 1, -.2, 1.5); f.latch(t + .12, .9, .2, 1.3); });
    add(SPECIAL, LIES + .42, (f, t) => { f.press(t, .8, 0, 1.3); f.rub(t + .03, .5, .16, 420, 240, 0, 0, .3, .9); });
    add(SPECIAL, LIES + 1.22, (f, t) => { f.latch(t, 1, 0, .8); [659, 988].forEach((hz, k) => f.mode(t + .05 + k * .09, hz, .6, .08, 0)); });
    for (const at of [5.4, 7.2]) add(SPECIAL, at, (f, t) => f.rub(t, 1.6, .1, 300, 900, -.7, .7, .45, .2));
  },
  // A switch, a hum, and a step up for every month.
  one() {
    for (let k = 0; k < 7; k++) add(SPECIAL, .45 + k * .14, (f, t) => f.latch(t, .4, (k - 3) * .15, 1.3));
    add(SPECIAL, LIGHTS, (f, t) => { f.latch(t, 1.3, .2, .7); f.mode(t + .03, 392, 1.1, .1); f.mode(t + .03, 588, 1.1, .05); });
    add(SPECIAL, GROWS, (f, t) => f.rub(t, .8, .35, 240, 1300, .2, 0, .75)); add(SPECIAL, GROWS + .8, (f, t) => { f.press(t, 1); f.foil(t + .04, .8); });
    you.months.forEach((v, m) => add(SPECIAL, MONTH(m), (f, t) => { if (v) f.mode(t, 392 * 2 ** ([0, 2, 4, 7, 9][m % 5] / 12 + Math.floor(m / 5)), .28, .07, (m - 5.5) * .1); else f.latch(t, .3); }));
    add(SPECIAL, 6.3, (f, t) => f.sheet(t, .4, .6, -.5, .5));
  },
};
if (you) SPECIALS[you.kind]();
const QUIET = { holiday: (t) => t < 1 ? 0 : 3, back: (t) => t < WAKES ? 0 : 4, weekend: (t) => t < LIFTS ? 1 : 3, one: (t) => t < GROWS + .8 ? 0 : 3 };

/** What the reader does by hand, played at once instead of from the timetable. */
const hand = (play) => (b, page, w, ...rest) => play(foley(b, page, w, false), w, ...rest);
export const sounds = {
  ask: hand((f, t) => { f.sheet(t, .22, .7, -.4, .1); f.latch(t + .16, .8); }),
  wait: hand((f, t) => f.latch(t, .34, 0, .8)),
  pick: hand((f, t) => { f.press(t, .7, 0, .8); f.mode(t + .02, 523, .3, .1); }),
  scan: hand((f, t, x) => f.latch(t, .26, (x - 540) / 540 * .66, .62)),
  // One stroke of the letter, never quite like the last. A punctuation mark is touched more lightly.
  key: hand((f, t, n, mark) => { const k = Math.sin(n * 12.9898) * 43758.5453, u = k - Math.floor(k); f.key(t, (mark ? .3 : .42) + u * .16, (u - .5) * .3, .88 + (n * .381966 % 1) * .26); }),
  poke: hand((f, t) => {
    f.mode(t, 240 + pokes.length % 3 * 60, .26, .24, 0, .9);
    f.press(t, .45, 0, .7);
    if (drawn.egg === "pixel") [784, 1047].forEach((hz, k) => f.mode(t + .05 + k * .07, hz, .09, .1));
    if (drawn.egg === "glow") f.mode(t + .04, 659, .9, .07);
    if (drawn.egg === "gold") { f.mode(t + .04, 2093, .8, .04); f.foil(t + .06, .7); }
    if (drawn.egg === "rainbow") { f.rub(t + .04, .5, .3, 2400, 5200, -.6, .6, .06, .8); f.foil(t + .1, .9); }
  }),
};

for (const list of cues) list.sort((a, b) => a[0] - b[0]);

// Background music.
const stab = (b, w, notes, v = .09, d = .16) => { const f = b.c.createBiquadFilter(), o = b.out(v, w, .004, d, .35); f.type = "lowpass"; f.frequency.setValueAtTime(3200, w); f.frequency.exponentialRampToValueAtTime(500, w + d); f.connect(o); for (const n of notes) b.tone("sawtooth", note(n), w, d, f); };
export const thick = (i, t) => i === SPECIAL ? QUIET[you.kind](t) : i === HIDDEN ? t < 1.75 ? 0 : t < COUNT ? 3 : 0 : i === 0 ? t < 2 ? 1 : t < 3.5 ? 0 : 2 : i === 5 ? t < 3 ? 0 : 1 : i === LAST ? t < 3 ? 0 : t < 12 ? 4 : t < 20 ? 1 : 0 : i === 1 ? t < .6 ? 0 : 3 : [0, 3, 3, 3, 4, 0, 4, 4, 3, 4, 4][i];
const ROOTS = [45, 41, 48, 43];
export const bar = (b, w, k, n, L) => { const r = ROOTS[n]; if (k % 4 === 0) b.kick(w, L > 1 ? .42 : .28); if (L > 1) { if ([2, 3, 6, 10, 11, 14].includes(k)) b.bass(r + (k % 4 === 3 ? 12 : 0), w, .13, .2); if (k % 4 === 2) b.hat(w, .045, .06); } if (L > 2) { if (k === 4 || k === 12) b.clap(w, .12); if (k % 2) b.hat(w, .014); } if (L > 3 && (k === 0 || k === 3 || k === 6 || (k === 14 && n % 2))) stab(b, w, [r + 12, r + 19, r + 24, r + (r === 45 ? 27 : 28)], .024, .12); };
