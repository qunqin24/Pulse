// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
//
// The robots a ring can show in place of a service's mark: Dominik Scholz's Open
// Bot Avatar (MIT, https://github.com/DominikScholz/open-bot-avatar), the same
// bundled renderer and figures the app uses. It hands back each frame as shapes
// and this paints them, as RobotMarkView does.

import { fluffyRenderer } from "./fluffy.js";

const still = matchMedia("(prefers-reduced-motion: reduce)");
const here = (name) => new URL(name, import.meta.url);

let engine;
/** The renderer and every figure's definition by id, fetched when a robot is first wanted. */
const load = () => engine ??= (async () => {
  const [gallery] = await Promise.all([
    fetch(here("open-bot-avatars.json")).then((reply) => reply.json()),
    new Promise((resolve, reject) => {
      document.head.append(Object.assign(document.createElement("script"), { src: here("open-bot-avatar.js"), onload: resolve, onerror: reject }));
    }),
  ]);
  const figures = new Map();
  for (const definition of [...globalThis.OpenBotAvatar.examples, ...gallery]) {
    const checked = globalThis.OpenBotAvatar.validateAvatar(definition);
    if (checked.ok && !figures.has(checked.value.id)) figures.set(checked.value.id, checked.value);
  }
  return { ...globalThis.OpenBotAvatar, figures };
})();

/** A mood is one of the renderer's states, as RobotMood picks them. */
const MOODS = {
  idle: ["idle", "neutral"], working: ["working", "neutral"], refreshing: ["thinking", "neutral"],
  spent: ["blocked", "neutral"], reset: ["done", "happy"],
  // Happy, but standing still: for the group photo of the yearly recap prototype.
  smiling: ["idle", "happy"],
};

let coats;
/** The fluffy renderer, made when a robot first wears its coat; null where it cannot be had, or was lost. */
const fluffy = (avatar) => {
  if (coats === undefined) coats = fluffyRenderer(avatar);
  if (coats?.lost) coats = null;
  return coats;
};

const outlines = new Map();
/** `room` is the canvas's width in figures: ribbons sweep well outside the figure's own box.
    Given `coats`, the body with its eyes is one fluffy image, and the dots and bars are pompoms. */
function paint(canvas, frame, room, definition, coats) {
  const size = canvas.clientWidth * devicePixelRatio;
  if (!size) return;
  if (canvas.width !== Math.round(size)) canvas.width = canvas.height = Math.round(size);
  const context = canvas.getContext("2d");
  const data = new Map(frame.paths.map((path) => [path.id, path]));
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.clearRect(0, 0, canvas.width, canvas.height);
  let coated = false;
  for (const shape of frame.shapes) {
    const mark = shape.key?.startsWith("mark-");
    const unit = size / 100 / room, edge = size * (1 - 1 / room) / 2;
    context.setTransform(unit, 0, 0, unit, edge, edge);
    context.transform(...frame.root);
    if (coats && !mark && shape.kind !== "ribbon") {
      if (shape.kind === "slice" && !coated) coats.coat(context, definition, frame, unit);
      coated ||= shape.kind === "slice";
      continue;
    }
    context.transform(...shape.matrix);
    if (coats && mark) {
      coats.pompom(context, data.get(shape.path).box, frame.color, unit);
      continue;
    }
    if (shape.kind === "slice") {
      const { id, d, evenOdd } = data.get(shape.path);
      if (!outlines.has(id)) outlines.set(id, new Path2D(d));
      context.fillStyle = frame.color;
      context.fill(outlines.get(id), evenOdd ? "evenodd" : "nonzero");
    } else if (shape.kind === "eye") {
      const { mark } = shape;
      context.fillStyle = context.strokeStyle = frame.ink;
      if (mark.shape === "pill") {
        context.beginPath();
        context.roundRect(mark.x, mark.y, mark.width, mark.height, mark.radius);
        context.fill();
      } else if (mark.shape === "arc") {
        context.lineWidth = mark.strokeWidth;
        context.lineCap = "round";
        context.stroke(new Path2D(mark.d));
      } else {
        context.fill(new Path2D(mark.d));
      }
    } else if (shape.kind === "ribbon") {
      const { x1, y1, x2, y2, stops } = shape.gradient;
      const gradient = context.createLinearGradient(x1, y1, x2, y2);
      stops.forEach((stop, index) => gradient.addColorStop(index / Math.max(stops.length - 1, 1), stop));
      context.fillStyle = gradient;
      context.fill(new Path2D(shape.d));
    }
  }
}

const robots = new Set();
let ticking = false;

/** One figure on one canvas. `figure`, `color`, `mood` and `material` can be changed at any time. */
export class Robot {
  constructor(canvas, { figure = "mug", color = "#D97757", mood = "idle", material = "flat", moves = true, room = 1 } = {}) {
    Object.assign(this, { canvas, figure, color, mood, material, moves, room, phase: Math.random() * 20 });
    robots.add(this);
    tick();
  }
  stop() { robots.delete(this); }

  /** Whether drawing it first has to make its shape, which takes a moment. */
  fresh(avatar) {
    const definition = avatar.figures.get(this.figure);
    return !this.drawn || (this.material === "fluffy" && definition && fluffy(avatar)?.has(definition) === false);
  }

  draw(avatar, now) {
    const { createAnimator, liveFrame, figures } = avatar;
    const definition = figures.get(this.figure);
    if (!definition) return;
    const [state, mood] = MOODS[this.mood];
    this.animator ??= createAnimator();
    const reducedMotion = still.matches || !this.moves;
    const step = this.animator.step({ now, state, mood, target: null, reducedMotion });
    paint(this.canvas, liveFrame(definition, {
      time: this.moves ? now / 1000 + this.phase : 0, state, mood, stateAge: step.stateAge, motionBlend: step.motionBlend,
      gaze: step.gaze, reducedMotion, size: 100, color: this.color,
    }), this.room, definition, this.material === "fluffy" ? fluffy(avatar) : null);
    this.drawn = this.looks;
  }

  get looks() { return `${this.figure} ${this.color} ${this.mood} ${this.material} ${this.canvas.clientWidth}`; }

  /** A robot that holds still is drawn once for each way it can look. */
  get due() {
    const { top, bottom, width } = this.canvas.getBoundingClientRect();
    if (!width || bottom < 0 || top > innerHeight) return false;
    return (this.moves && !still.matches) || this.drawn !== this.looks;
  }
}

/** Thirty frames a second, as in the app, and nothing at all while there is no robot. */
async function tick() {
  if (ticking) return;
  ticking = true;
  try {
    const loaded = await load();
    let last = 0;
    const next = (now) => {
      if (!robots.size) { ticking = false; return; }
      requestAnimationFrame(next);
      if (now - last < 32) return;
      last = now;
      // A figure's first frame builds its shape, which takes a moment: one new one a frame.
      let built = false;
      for (const robot of robots) {
        if (!robot.canvas.isConnected) { robot.stop(); continue; }
        if (!robot.due) continue;
        const fresh = robot.fresh(loaded);
        if (fresh && built) continue;
        built ||= fresh;
        robot.draw(loaded, now);
      }
    };
    requestAnimationFrame(next);
  } catch {
    // Without the renderer the rings keep the services' marks.
    robots.clear();
    ticking = false;
  }
}
