// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
//
// The Pulse panel, drawn for the web. Its outlines, sizes, colours and springs
// are the app's: DockLayout and DockBerthShape (UsageDockView.swift),
// DetailCardLayout, UsageBubbleShape, ContinuousCorner, DropletTether.fluidTurn
// and UsageTint. Lengths below are the app's points at its standard size;
// `scale` turns them into pixels.

import { Robot } from "./robots.js";

const RAIL = 64, RING = 36, GAP = 30, END = 46, LABEL = 6 + 16;
const FLARE = { height: 24, width: 38 }, CORNER = 26;
const FOLDED = { width: 6, length: 96 };
const CARD = { width: 250, radius: 20, tail: 20, tailWidth: 40, gap: 8 };
/** Where the card starts, out from the screen's edge. */
const CLEAR = RAIL + CARD.gap + CARD.tail;

const still = matchMedia("(prefers-reduced-motion: reduce)");
export const wait = (ms) => new Promise((resolve) => setTimeout(resolve, still.matches ? 0 : ms));
const left = (used) => 100 - used;
const put = (pattern, value) => pattern.replace("%@", value);
const level = (used) => used < 50 ? "good" : used < 75 ? "caution" : "warning";
const clamp = (value, low, high) => Math.min(Math.max(value, low), Math.max(low, high));

// MARK: Outlines

/** The flare's turn from (0,0) heading along x to (1,1) heading along y. */
const flareTurn = (() => {
  const steps = 32, points = [];
  let x = 0, y = 0;
  for (let i = 0; i < steps; i++) {
    const s = (i + .5) / steps;
    const heading = Math.PI / 2 * (.5 * s + .5 * (1 - Math.cos(Math.PI * s)) / 2);
    points.push([x += Math.cos(heading) / steps, y += Math.sin(heading) / steps]);
  }
  return points.map(([a, b]) => [a / x, b / y]);
})();

/** The rail growing out of an edge on its right, `w` deep and `h` along it. */
function railPoints(w, h, openness) {
  const f = Math.min(FLARE.height * openness, h / 2);
  const corner = FOLDED.width + (CORNER - FOLDED.width) * openness;
  const r = clamp(corner, 0, Math.min(w, (h - 2 * f) / 2));
  const fw = clamp(FLARE.width * openness, 0, w - r);
  const points = [[r, f], [w - fw, f]];
  for (const [a, b] of flareTurn) points.push([w - fw + a * fw, f - b * f]);
  points.push([w, h]);
  // The same turn, walked from the edge back to the body.
  for (const [a, b] of flareTurn) points.push([w - b * fw, h - a * f]);
  points.push([r, h - f]);
  const bend = (cx, cy, from, to) => {
    for (let i = 1; i <= 24; i++) {
      const t = i / 24 * Math.PI / 2;
      const along = Math.sqrt(Math.max(Math.cos(t), 0)), across = Math.sqrt(Math.sin(t));
      points.push([cx + r * (from[0] * along + to[0] * across), cy + r * (from[1] * along + to[1] * across)]);
    }
  };
  bend(r, h - f - r, [0, 1], [-1, 0]);
  bend(r, f + r, [-1, 0], [0, -1]);
  return points;
}

/** One smoothed corner, as path commands: a short arc between two easing cubics. */
function smoothCorner(x, y, u, v, radius, budget) {
  const s = .6, r = Math.min(radius, budget);
  let p = (1 + s) * r;
  const measure = Math.PI / 2 * (1 - s);
  const arc = Math.sin(measure / 2) * r * Math.SQRT2;
  const c = r * Math.tan((Math.PI / 2 - measure) / 4) * Math.cos(Math.PI / 4 * s);
  const d = c * Math.tan(Math.PI / 4 * s);
  let b = (p - arc - c - d) / 3, a = 2 * b;
  if (p > budget) {
    const room = Math.max(budget - d - arc - c, 0);
    b = Math.min(b, room - room / 6);
    a = room - b;
    p = budget;
  }
  const at = (i, j) => [x - u[0] * p + u[0] * i + v[0] * j, y - u[1] * p + u[1] * i + v[1] * j].map((n) => n.toFixed(2)).join(" ");
  return `L${at(0, 0)}C${at(a, 0)} ${at(a + b, 0)} ${at(a + b + c, d)}`
    + `A${r} ${r} 0 0 1 ${at(p - d, arc + d)}`
    + `C${at(p, arc + d + c)} ${at(p, arc + d + c + b)} ${at(p, arc + d + c + a + b)}`;
}

/**
 * The card with its tail at `tip`, measured along the side facing the rail; `k` is the scale, `o` moves it.
 * One outline all the way round: on glass, a tail laid over the card would show its own edge inside it.
 */
function cardPath(w, h, tip, dock, k, o = 0) {
  const { radius, tail, tailWidth } = CARD, budget = Math.min(w, h) / 2 * k;
  const W = w * k + o, H = h * k + o, R = radius * k;
  const corners = [
    [W, o, [1, 0], [0, 1]], [W, H, [0, 1], [-1, 0]], [o, H, [-1, 0], [0, -1]], [o, o, [0, -1], [1, 0]],
  ].map((corner) => smoothCorner(...corner, R, budget));

  const beside = dock === "right" || dock === "left", length = beside ? h : w;
  const base = dock === "right" ? w : dock === "bottom" ? h : 0;
  const out = dock === "right" || dock === "bottom" ? 1 : -1;
  // A corner starts turning this far from it (`smoothCorner`), and the tail keeps clear of that.
  const turn = Math.min(radius * 1.6, length / 2);
  const half = clamp(length / 2 - turn, 0, tailWidth / 2);
  const centre = clamp(tip, turn + half, length - turn - half);
  const point = clamp(tip, centre - half, centre + half);
  const at = (reach, across) => {
    const along = base + reach * out;
    return (beside ? [along, across] : [across, along]).map((n) => (n * k + o).toFixed(2)).join(" ");
  };
  // Clockwise, like the corners.
  const q = dock === "right" || dock === "top" ? half : -half;
  const first = { top: 0, right: 1, bottom: 2, left: 3 }[dock];
  return `M${at(0, centre - q)}`
    + `C${at(0, centre - q / 2)} ${at(tail * .55, point - q * .22)} ${at(tail, point)}`
    + `C${at(tail * .55, point + q * .22)} ${at(0, centre + q / 2)} ${at(0, centre + q)}`
    + [0, 1, 2, 3].map((turned) => corners[(first + turned) % 4]).join("") + "Z";
}

// MARK: Springs

/** SwiftUI's spring(response:dampingFraction:), stepped by the display. */
class Spring {
  constructor(value, response, damping) {
    this.value = this.target = value;
    this.speed = 0;
    this.stiffness = (2 * Math.PI / response) ** 2;
    this.friction = 4 * Math.PI * damping / response;
  }
  jump(value) { this.value = this.target = value; this.speed = 0; }
  step(dt) {
    for (let t = 0; t < dt; t += 1 / 480) {
      this.speed += ((this.target - this.value) * this.stiffness - this.speed * this.friction) / 480;
      this.value += this.speed / 480;
    }
    if (Math.abs(this.target - this.value) < .0005 && Math.abs(this.speed) < .005) this.jump(this.target);
  }
  get resting() { return this.value === this.target && this.speed === 0; }
}

// MARK: Panel

const mark = (icon) => `<svg aria-hidden="true"><use href="#${icon}"/></svg>`;

/** What a ring and a card can show beyond the defaults, each a setting in the app. */
const PLAIN = {
  clock: false, second: false, busy: false, remaining: true,
  robots: false, mood: "idle", material: "flat", forecast: false, value: false, history: false, credits: false, cache: false, share: false, cardless: false,
};
export const shown = (used, remaining) => remaining ? left(used) : used;

/**
 * A ring at UsageRingView's sizes: the limit, then as asked the next limit inside
 * it, the window's clock outside it and the mark of a CLI at work.
 */
export function ringMarkup({ icon, limits: [first, second] }, { clock, second: showsSecond, busy, robots, remaining }) {
  const inner = showsSecond && second, size = inner ? (busy && !robots ? 13 : 16) : 20;
  const circle = (name, r, extra = "") => `<circle class="${name}" cx="18" cy="18" r="${r}"${extra}/>`;
  const arc = (name, r, part) => circle(name, r, ` pathLength="100" transform="rotate(-90 18 18)" stroke-dasharray="${part} 200"`);
  return `<svg class="${level(first.used)}" viewBox="0 0 36 36" aria-hidden="true">${circle("track", 18)}`
    + arc("arc", 18, shown(first.used, remaining))
    + (inner ? `<g class="${level(second.used)}">${circle("track", 13)}${arc("arc second", 13, shown(second.used, remaining))}</g>` : "")
    + (clock && first.elapsed !== undefined ? circle("clock track", 24) + arc("clock", 24, first.elapsed) : "")
    + (busy && !robots ? circle("busy", inner ? 9 : 13, ' pathLength="100" stroke-dasharray="22 78"') : "")
    + `<use class="mark" href="#${icon}" x="${18 - size / 2}" y="${18 - size / 2}" width="${size}" height="${size}"/></svg>`;
}

/**
 * One panel, docked to an edge of the window or, given a `frame`, of that element.
 *
 * `text` holds the app's own sentences ("%@ left"). An account is
 * `{ icon, name, limits: [{ title, used, reset }] }`, its first limit on the ring.
 * A limit can have `elapsed` (percent of its window), `value` and `forecast`
 * ({ text, short }), and an account `plan`, `history`, `robot`, `share` ([name, percent] each), and `credits`
 * and `cache`, lines of a name and a value.
 */
export class Panel {
  constructor(root, { accounts, text, frame = null, dock = "right", surface = "black", pinned = false, onSelect = () => {} }) {
    Object.assign(this, { root, text, frame, dock, pinned, onSelect });
    this.folds = false;
    this.look = { ...PLAIN };
    this.selected = 0;
    this.scale = 1;
    this.card = { start: new Spring(0, .28, .84), size: new Spring(0, .28, .84), tip: new Spring(0, .28, .84) };
    this.openness = new Spring(0, .32, .86);
    this.length = new Spring(0, .32, .86);
    root.dataset.surface = surface;
    root.innerHTML = `<div class="card"><i class="glass"></i><svg><path/></svg><div class="card-body"></div></div>
      <div class="rail"><i class="glass"></i><svg><path/></svg><i class="grip"></i><div class="rings"></div></div>`;
    const part = (selector) => root.querySelector(selector);
    this.rail = part(".rail"); this.railShape = part(".rail path"); this.railGlass = part(".rail .glass");
    this.box = part(".card"); this.cardShape = part(".card path"); this.cardGlass = part(".card .glass");
    this.body = part(".card-body");
    this.setAccounts(accounts);
    this.length.jump(this.length.target);

    root.addEventListener("pointerenter", () => this.arrive());
    // A finger lifting is not a pointer leaving; a touch elsewhere is.
    root.addEventListener("pointerleave", (event) => event.pointerType === "mouse" && this.leave());
    root.addEventListener("focusout", (event) => root.contains(event.relatedTarget) || this.leave());
    document.addEventListener("pointerdown", (event) => root.contains(event.target) || this.leave(0));
  }

  get vertical() { return this.dock === "right" || this.dock === "left"; }
  get label() { return LABEL + (this.look.clock ? 5 : 0); }
  get step() { return RING + GAP + (this.vertical ? this.label : 0); }
  get railLength() { return 2 * END + this.accounts.length * this.step - GAP; }
  /** A ring's centre along the rail, from the rail's middle. */
  ringCentre(index) { return END + index * this.step + RING / 2 - this.railLength / 2; }
  /** Whether the card shows more than the limits; it then says the plan and when it was read too. */
  get detailed() { return ["forecast", "value", "history", "credits", "cache", "share"].some((part) => this.look[part]); }
  cardHeight(index) {
    const account = this.accounts[index], { limits } = account, { look } = this;
    const lines = (kind) => look[kind] ? limits.filter((limit) => limit[kind]).length * 20 : 0;
    return 36 + 19 + (this.detailed ? 17 : 0) + limits.length * 62 + lines("value") + lines("forecast")
      + (look.share && account.share ? 61 : 0) + (look.credits && account.credits ? account.credits.length * 28 : 0)
      + this.recordsHeight(account);
  }
  /** The part under the line: this Mac's records, the prompt cache at their end. */
  recordsHeight({ history, cache }) {
    const records = this.look.history && history, last = this.look.cache && cache;
    return records || last ? (records ? 190 : 43) + (last ? 21 : 0) : 0;
  }

  setAccounts(accounts) {
    const known = new Map((this.accounts ?? []).map((account, index) => [account.name, this.arcs[index]]));
    this.accounts = accounts;
    this.selected = Math.min(this.selected, accounts.length - 1);
    this.arcs = accounts.map((account) => known.get(account.name) ?? new Spring(0, .5, .85));
    this.drawRings();
    this.fillCard();
    this.markSelected();
    this.length.target = this.railLength;
  }

  drawRings() {
    const { look } = this;
    this.root.querySelector(".rings").innerHTML = this.accounts.map((account) => {
      const { used } = account.limits[0], percent = `${shown(used, look.remaining)}%`;
      return `<button class="ring" type="button" aria-pressed="false" aria-label="${account.name}, ${put(look.remaining ? this.text.left : this.text.used, percent)}">
        ${ringMarkup(account, look)}${look.robots ? '<canvas aria-hidden="true"></canvas>' : ""}<span class="percent">${percent}</span></button>`;
    }).join("");
    this.root.classList.toggle("clocked", look.clock);
    this.root.classList.toggle("robotic", look.robots);
    this.root.classList.toggle("cardless", look.cardless);
    this.root.classList.toggle("seconds", look.second);
    this.rings = [...this.root.querySelectorAll(".ring")];
    this.ringArcs = this.rings.map((ring) => ring.querySelector(".arc"));
    this.robots?.forEach((robot) => robot.stop());
    this.robots = look.robots ? this.rings.map((ring, index) => new Robot(ring.querySelector("canvas"), this.accounts[index].robot)) : [];
    this.setMoods();
    this.rings.forEach((ring, index) => {
      for (const event of ["pointerenter", "focus", "click"]) {
        ring.addEventListener(event, () => { this.touched = true; this.arrive(); this.select(index); this.showCard(true); });
      }
    });
  }

  /** The chosen ring's robot shows the mood asked for; the others are at rest. */
  setMoods() {
    this.robots.forEach((robot, index) => {
      robot.mood = index === this.selected ? this.look.mood : "idle";
      robot.material = this.look.material;
    });
  }

  /** Redraws what the settings change: the rings, the rail they make and the card. */
  setLook(look) {
    const changed = Object.keys(PLAIN).filter((key) => look[key] !== undefined && look[key] !== this.look[key]);
    if (!changed.length) return;
    Object.assign(this.look, look);
    if (changed.every((key) => key === "mood" || key === "material")) { this.setMoods(); return; }
    this.drawRings();
    this.markSelected();
    this.fillCard();
    if (!this.span) return;
    this.place();
    this.aim();
    this.arcs.forEach((arc, index) => { if (arc.target) arc.target = shown(this.accounts[index].limits[0].used, this.look.remaining); });
    this.animate();
  }

  // MARK: Layout

  layOut() {
    const width = this.frame ? this.frame.clientWidth : document.documentElement.clientWidth;
    const height = this.frame ? this.frame.clientHeight : innerHeight;
    if (!width || !height) return;
    this.span = { width, height };
    const longest = 2 * END + this.accounts.length * (RING + GAP + this.label) - GAP;
    this.scale = this.frame
      ? clamp(Math.min(width / 410, this.vertical || this.frame.dataset.fits ? height / Math.max(longest, this.detailed ? 572 : 0) : 9, (width - 8) / (this.vertical ? 1 : this.railLength)), .5, 1.15)
      : clamp(Math.min((height - 72) / longest, width / 1060, height / 572), .8, 1.42);
    this.root.style.setProperty("--s", this.scale.toFixed(3));
    this.root.dataset.dock = this.dock;
    this.place();
    this.aim();
    this.rest(this.card.start, this.card.size, this.card.tip);
    this.draw();
    this.fit();
  }

  /** The rail and its rings, at the size `layOut` found. */
  place() {
    const length = this.railLength * this.scale, depth = RAIL * this.scale;
    this.rail.style.width = `${this.vertical ? depth : length}px`;
    this.rail.style.height = `${this.vertical ? length : depth}px`;
    this.rings.forEach((ring, index) => {
      const start = (this.ringCentre(index) + this.railLength / 2 - RING / 2) * this.scale;
      const middle = (RAIL - RING) / 2 * this.scale;
      ring.style.top = `${this.vertical ? start : middle}px`;
      ring.style.left = `${this.vertical ? 0 : start - middle}px`;
    });
    this.length.target = this.railLength;
  }

  aim() {
    if (!this.span) return;
    const size = this.cardHeight(this.selected), length = this.vertical ? size : CARD.width;
    const centre = this.ringCentre(this.selected);
    const room = (this.vertical ? this.span.height : this.span.width) / 2 / this.scale - 10;
    this.card.size.target = size;
    this.card.start.target = clamp(centre - length / 2, -room, room - length);
    this.card.tip.target = centre;
  }

  rest(...springs) { springs.forEach((spring) => spring.jump(spring.target)); }
  get springs() { return [...Object.values(this.card), this.openness, this.length, ...this.arcs]; }

  animate() {
    if (still.matches) { this.rest(...this.springs); this.draw(); return; }
    if (this.frameRequest) return;
    let last = performance.now();
    const tick = (now) => {
      const dt = clamp((now - last) / 1000, 0, .25);
      last = now;
      this.springs.forEach((spring) => spring.resting || spring.step(dt));
      this.draw();
      this.frameRequest = this.springs.every((spring) => spring.resting) ? 0 : requestAnimationFrame(tick);
    };
    this.frameRequest = requestAnimationFrame(tick);
  }

  draw() {
    const { scale, dock } = this, open = Math.max(this.openness.value, 0);
    const w = FOLDED.width + (RAIL - FOLDED.width) * open;
    const h = FOLDED.length + (this.length.value - FOLDED.length) * open;
    const inset = (this.railLength - h) / 2;
    const near = dock === "right" || dock === "bottom";
    const outline = "M" + railPoints(w, h, open).map(([x, y]) => {
      const along = (y + inset) * scale, depth = (near ? RAIL - w + x : w - x) * scale;
      return (this.vertical ? [depth, along] : [along, depth]).map((n) => n.toFixed(2)).join(" ");
    }).join("L") + "Z";
    this.railShape.setAttribute("d", outline);

    this.arcs.forEach((arc, index) => {
      const shown = clamp(arc.value, 0, 100);
      this.ringArcs[index].style.strokeDasharray = `${shown} 200`;
      this.ringArcs[index].style.opacity = shown > .2 ? 1 : 0;
    });

    const size = this.card.size.value, start = this.card.start.value;
    const out = { right: -CLEAR - CARD.width, left: CLEAR, bottom: -CLEAR - size, top: CLEAR }[dock];
    const [x, y] = this.vertical ? [out, start] : [start, out];
    this.box.style.transform = `translate(${x * scale}px, ${y * scale}px)`;
    this.box.style.height = `${size * scale}px`;
    const bubble = cardPath(CARD.width, size, this.card.tip.value - start, dock, scale);
    this.cardShape.setAttribute("d", bubble);
    if (this.root.dataset.surface === "glass") {
      this.railGlass.style.clipPath = `path("${outline}")`;
      // The tail reaches outside the card, so its glass has to as well.
      const reach = CARD.tail * scale;
      this.cardGlass.style.inset = `${-reach}px`;
      this.cardGlass.style.clipPath = `path("${cardPath(CARD.width, size, this.card.tip.value - start, dock, scale, reach)}")`;
    }
  }

  // MARK: Choosing

  fillCard() {
    const account = this.accounts[this.selected], { icon, name, limits, plan, history, share, credits, cache } = account, { text, look } = this;
    const line = ([title, value]) => `<div class="row fits"><span>${title}</span><b>${value}</b></div>`;
    const records = this.recordsHeight(account);
    this.body.innerHTML = `<h3>${mark(icon)}${put(text.usage, name)}${this.detailed && plan ? `<small>${plan}</small>` : ""}</h3>`
      + (this.detailed ? `<p class="read">${text.updated}</p>` : "")
      + limits.map(({ title, used, reset, value, forecast }) => {
        const percent = shown(used, look.remaining);
        return `<div class="limit ${level(used)}"><div>${title}</div>
          <div class="meter"><i style="width:${percent}%"></i></div>
          <div class="fits"><b>${put(look.remaining ? text.left : text.used, `${percent}%`)}</b><small>${reset ? put(text.resets, reset) : ""}</small></div>
          ${look.value && value ? `<p class="fits">${value}</p>` : ""}
          ${look.forecast && forecast ? `<p class="fits${forecast.short ? " short" : ""}">${forecast.text}</p>` : ""}</div>`;
      }).join("")
      + (look.share && share ? `<div class="share"><div class="fits">${text.share}</div>
          <div class="split">${share.map(([, percent]) => `<i style="flex:${percent}"></i>`).join("")}</div>
          <div class="legend">${share.map(([product, percent]) => `<span><i></i>${product} <small>${percent}%</small></span>`).join("")}</div></div>` : "")
      + (look.credits && credits ? `<div class="values">${credits.map(line).join("")}</div>` : "")
      + (records ? `<div class="history" style="height:calc(${records - 14}px * var(--s))"><h4>${text.mac}</h4>${look.history && history ? `
          <div class="spans">${history.spans.map(([title, tokens, cost]) => `<div><span>${title}</span><b>${tokens}</b><span>${cost}</span></div>`).join("")}</div>
          <div class="days">${history.days.map((day) => `<i style="height:${Math.max(day * 100, 4)}%"></i>`).join("")}</div>
          ${history.rows.map(line).join("")}` : ""}${look.cache && cache ? line(cache) : ""}</div>` : "");
    this.fit();
  }

  /** A line too long for the card is set smaller, as the app's is. */
  fit() {
    for (const line of this.body.querySelectorAll(".fits")) {
      line.style.fontSize = "";
      if (line.scrollWidth > line.clientWidth) line.style.fontSize = `${Math.max(line.clientWidth / line.scrollWidth * .985, .6)}em`;
    }
  }

  markSelected() {
    this.rings.forEach((ring, index) => ring.setAttribute("aria-pressed", index === this.selected));
  }

  select(index) {
    if (index === this.selected) return;
    this.selected = index;
    this.markSelected();
    this.setMoods();
    const swap = () => { this.fillCard(); this.body.classList.remove("changing"); };
    clearTimeout(this.changing);
    if (this.root.classList.contains("carded")) {
      this.aim();
      this.body.classList.add("changing");
      this.changing = setTimeout(swap, still.matches ? 0 : 110);
    } else {
      swap();
      this.aim();
      this.rest(...Object.values(this.card));
    }
    this.animate();
    this.onSelect(this.accounts[index]);
  }

  // MARK: Open, folded, moved

  showCard(shows) { this.root.classList.toggle("carded", shows && this.openness.target === 1); }

  setOpen(open) {
    this.openness.target = open ? 1 : 0;
    this.root.classList.toggle("open", open);
    if (!open) this.showCard(false);
    this.animate();
  }

  arrive() {
    clearTimeout(this.leaving);
    if (!this.moving && this.openness.target === 0) this.setOpen(true);
  }

  leave(delay = 320) {
    clearTimeout(this.leaving);
    this.leaving = setTimeout(() => {
      if (!this.pinned) this.showCard(false);
      if (this.folds) this.setOpen(false);
    }, delay);
  }

  /** Opens for the first time: the rail, then each arc, then the card. */
  async start() {
    this.setOpen(!this.folds);
    for (const [index, arc] of this.arcs.entries()) {
      await wait(index ? 70 : 160);
      arc.target = shown(this.accounts[index].limits[0].used, this.look.remaining);
      this.animate();
    }
    await wait(250);
    this.showCard(this.pinned);
  }

  fillArcs() {
    this.arcs.forEach((arc, index) => { arc.target = shown(this.accounts[index].limits[0].used, this.look.remaining); });
    this.animate();
  }

  /** `dock`, `surface`, `folds` (when idle) `pinned` (the card stays), `select`, an account's name, and any of PLAIN. Moving folds it first. */
  async set({ dock = this.dock, surface = this.root.dataset.surface, folds = this.folds, pinned = this.pinned, select, ...look }) {
    const turn = this.turn = (this.turn ?? 0) + 1;
    clearTimeout(this.leaving);
    Object.assign(this, { folds, pinned });
    this.root.dataset.surface = surface;
    const known = this.accounts.findIndex((account) => account.name === select);
    if (dock !== this.dock) {
      this.moving = true;
      this.setOpen(false);
      await wait(260);
      if (turn !== this.turn) return;
      this.dock = dock;
      this.setLook(look);
      this.layOut();
      this.rest(this.length);
      this.moving = false;
    }
    this.moving = false;
    this.setLook(look);
    if (known >= 0) this.select(known);
    this.setOpen(!folds);
    this.draw();
    await wait(140);
    if (turn === this.turn) this.showCard(pinned);
  }
}
