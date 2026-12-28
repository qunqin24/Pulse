// The letter from Pulse's author, one sheet at a time, and a line to oneself that is sealed until the next year.
import { SHEETS, SONG, L } from "./words.js";
import { T } from "../../shared/words.js";
import { ART } from "./art.js";
import { SCENES, dots } from "./dots.js";

/** The line for next year: in the app's own settings, or in the browser when there is no app around it. */
const KEY = "pulse-recap-2026-capsule", app = globalThis.webkit?.messageHandlers?.yearRecap, capsuleLine = {
  get kept() { return app ? globalThis.PULSE_YEAR.kept ?? null : localStorage.getItem(KEY); },
  keep(text) { if (app) { globalThis.PULSE_YEAR.kept = text; app.postMessage({ act: "keep", line: text }); } else localStorage.setItem(KEY, text); },
}, still = matchMedia("(prefers-reduced-motion: reduce)");
const make = (tag, props = {}, ...inner) => { const el = Object.assign(document.createElement(tag), props); el.append(...inner); return el; };
/** When a typist strikes each character of each line: a little uneven, quicker where a word takes many of them, resting at a mark. */
const PACE = { en: .036, ru: .034, ko: .078 }[T.html] ?? .098;
function typed(say) {
  let t = .35, n = 0; const lines = say.map((text) => { const at = [...text].map((c) => { const now = t, wobble = Math.sin(++n * 12.9898) * 43758.5453; t += (/[\w ]/.test(c) ? Math.min(.062, PACE) : PACE) + (wobble - Math.floor(wobble) - .5) * PACE / 2 + (/[，、,:]/.test(c) ? .16 : /[。？.?!]/.test(c) ? .2 : 0); return now; }); t += .42; return at; });
  const told = t - .5; return { lines, starts: lines.map((l) => l[0]), told, read: Math.max(6.5, told + 2.3) };
}
/** A line as single characters that appear when they are struck, kept in words so no mark starts a row. `*…*` is marked. */
const pieces = new Intl.Segmenter(T.html, { granularity: "word" });
function line(says, at, next) {
  const p = make("p"); p.setAttribute("aria-label", says.replaceAll("*", "")); let i = 0; const time = (k) => `${(at?.[k] ?? 0).toFixed(3)}s`;
  let last = null;
  const strike = (el, word) => { for (const c of word) { const b = make("b", { textContent: c }); b.style.setProperty("--d", time(i)); b.style.setProperty("--w", at ? `${((at[i + 1] ?? next) - at[i]).toFixed(3)}s` : "0s"); i++; el.append(b); } };
  says.split("*").forEach((part, k) => { if (!part) return; const words = []; let open = false;
    // A mark stays with the word before it, a bracket with the one after; a space is a space, so a row can end at it.
    for (const { segment, isWordLike } of pieces.segment(part)) { if (segment === " ") { words.push(segment); open = false; } else if (open) { words[words.length - 1] += segment; open = false; } else if (!isWordLike && !/[（“「]/.test(segment) && words.length && words.at(-1) !== " ") words[words.length - 1] += segment; else if (!isWordLike && !words.length && last) strike(last, segment); else { words.push(segment); open = /[（“「]/.test(segment); } }
    const group = make(k % 2 ? "mark" : "span"); group.setAttribute("aria-hidden", "true"); for (const word of words) { if (word === " ") { group.append(" "); i++; continue; } last = make("i"); strike(last, word); group.append(last); }
    group.style.setProperty("--d", at ? `${(at[i - 1] + .15).toFixed(2)}s` : "0s"); p.append(group); });
  return p;
}
/** The strokes to hear: one for each character, but no closer than a hand can type, for the languages that run faster. */
function strokes(say, lines) {
  let last = -1; const keys = [];
  say.forEach((text, i) => [...text].forEach((c, k) => { const at = lines[i][k]; if (c === " " || at - last < .08) return; last = at; keys.push({ at, mark: /\p{P}/u.test(c) }); }));
  return keys;
}
/** `hold(on)` stops the story behind it. The only sound of the letter is its typing, under whatever song is on. */
export function letterbox({ stage, hold, sound }) {
  const state = {}; let at = 0, all = false, timers = [], turning = 0, clock, tick, spoken = 0, pressed = 0, frozen = null, keys = [], struck = 0;
  const art = make("div", { className: "art" }), words = make("div", { className: "words" }), count = make("span", { className: "count" }), more = make("p", { className: "more", textContent: L.hold }), bar = make("i"), gauge = make("div", { className: "gauge" }, bar);
  const close = make("button", { className: "shut", textContent: L.close }), sheet = make("div", { className: "sheet" }, close, count, gauge, art, words, more), cover = make("div", { className: "cover", innerHTML: "<i class=back></i><i class=paper></i><i class=front></i><i class=flap></i><b></b>" });
  // The envelope waits, sealed, so there is time to go and put the song on.
  const online = make("a", { className: "online", textContent: L.online, target: "_blank", rel: "noopener noreferrer" }), leave = make("button", { className: "shut", textContent: L.close }), before = make("div", { className: "before" }, make("p", { textContent: L.unseal }), make("div", { className: "song" }, make("small", { textContent: L.song }), make("strong", { textContent: SONG.name }), make("span", { textContent: SONG.by }), make("div", {}, ...SONG.links.map(([name, href, web]) => { const a = make("a", { textContent: name, href }); a.addEventListener("click", () => { online.href = web; online.classList.add("on"); }); return a; })), online), leave);
  const canvas = make("canvas", { width: 1080, height: 1920 }), over = make("canvas", { className: "over", width: 1080, height: 1920 }); sheet.prepend(canvas, over);
  const box = make("section", { id: "letter" }, cover, sheet, before); box.setAttribute("aria-label", L.label); stage.append(box);
  // Everything on a sheet is timed by animations, so a finger that rests on the letter stops all of it at once.
  const sea = dots(canvas, over, { now: () => still.matches ? 20 : (tick?.currentTime ?? 0) / 1000, night: (on) => sheet.classList.toggle("night", on), still: still.matches });
  const later = (f, s, frames = []) => { const a = bar.animate(frames, { duration: s * 1000, fill: "forwards" }); a.onfinish = f; timers.push(a); return a; }, quiet = () => { timers.forEach((a) => a.cancel()); timers = []; clock = null; };
  const freeze = () => { frozen = [...new Set([...(frozen ?? []), ...box.getAnimations({ subtree: true }).filter((a) => a.playState === "running")])]; frozen.forEach((a) => a.pause()); }, thaw = () => { const list = frozen ?? []; frozen = null; list.forEach((a) => { if (a.playState === "paused") a.play(); }); };

  // Shown all at once, the picture and the stars run up to where the words are, and there is still time to read.
  // What is hardly behind is left alone. They are moved frame by frame: WebKit throws an animation back when its speed is set.
  const hurry = () => {
    const late = still.matches ? [] : [tick, ...art.getAnimations({ subtree: true })].map((a) => [a, a.currentTime]).filter(([, from]) => from < spoken - 600); if (!late.length) return;
    const run = later(() => {}, .6), step = () => { if (run.playState === "idle") return; const k = Math.min(1, run.currentTime / 600); if (!frozen) late.forEach(([a, from]) => { a.currentTime = from + (spoken - from) * k; }); if (k < 1) requestAnimationFrame(step); }; step();
  };
  // Struck by the letter's own clock: at rest while a finger holds it, silent as soon as the words are all there.
  const hush = () => { keys = []; }, type = (list = keys) => { if (!list.length || list !== keys) return; const now = tick.currentTime / 1000; while (struck < keys.length && keys[struck].at < now + .03) { const { at: due, mark } = keys[struck++]; if (due > now - .1) sound?.("key", Math.max(0, due - now), struck, mark); } if (struck < keys.length) requestAnimationFrame(() => type(list)); };
  const stays = () => ["capsule", "year"].includes(SHEETS[at].art), finish = () => { if (all) return; all = true; hush(); words.classList.add("all"); more.classList.toggle("on", !stays() && (still.matches || at === 0)); hurry(); if (clock) clock.currentTime = Math.max(clock.currentTime, Math.min(spoken, clock.effect.getTiming().duration - 5000)); };
  function lay(k) {
    quiet(); at = k; all = false; const { art: name, say } = SHEETS[k], { lines, starts, told, read } = typed(say.map((s) => s.replaceAll("*", ""))), when = (i) => still.matches ? 0 : told + .2 + (i - say.length) * .6;
    spoken = told * 1000; box.dataset.sheet = name; count.textContent = `${k + 1} / ${SHEETS.length}`; more.classList.remove("on"); words.className = "words"; quiet(); more.textContent = still.matches ? L.next : L.hold; tick = later(() => {}, 36e3); state.fly = undefined; const scene = SCENES[name](still.matches && name === "year" ? [0, 0, 0, 99] : starts, state);
    art.className = "art"; art.innerHTML = ART[name](still.matches ? say.map(() => 0) : starts); sea.to(scene, name === "year" ? [850, 1700] : name === "capsule" ? [0, 1] : [["open", "post", "crowd"].includes(name) ? 915 : 1070, 1760]);
    words.replaceChildren(...say.map((s, i) => still.matches ? line(s) : line(s, lines[i], starts[i + 1] ?? told + 2.4)));
    keys = still.matches ? [] : strokes(say.map((s) => s.replaceAll("*", "")), lines); struck = 0; type();
    if (name === "capsule") art.append(capsule());
    if (name === "year") { const end = make("button", { className: "last", textContent: L.last }); end.onclick = shut; words.append(make("p", { className: "sign", textContent: L.sign }), end); [...words.children].slice(-2).forEach((el, i) => el.style.setProperty("--d", `${when(say.length + i)}s`)); }
    // A language that takes more room is set smaller, never past the edge of the page.
    const room = { capsule: 360, year: 1050 }[name] ?? 730; words.style.fontSize = ""; for (let size = name === "year" ? 48 : 52; size > 34 && words.scrollHeight > room; size -= 2) words.style.fontSize = `${size - 2}px`;
    later(finish, still.matches ? .1 : told);
    // It turns by itself, except where there is something to write, and at the end.
    gauge.classList.toggle("on", !stays() && !still.matches); if (!stays() && !still.matches) { clock = later(() => turn(at + 1), read, [{ transform: "scaleX(0)" }, { transform: "scaleX(1)" }]); }
    if (frozen) freeze();
  }
  const turn = (k) => { if (turning || !box.classList.contains("on") || k < 0 || k >= SHEETS.length) return; if (!pressed) thaw(); hush(); sheet.classList.add("away"); turning = setTimeout(() => { turning = 0; sheet.classList.remove("away"); lay(k); }, still.matches ? 0 : 340); };
  const on = () => { if (!all) { if (frozen) thaw(); finish(); } else if (SHEETS[at].art !== "capsule" && at < SHEETS.length - 1) turn(at + 1); };

  // ---- A line for next year. It stays in this browser.
  function capsule() {
    const kept = capsuleLine.kept, form = make("form", { className: "capsule" }), field = make("textarea", { maxLength: 60, placeholder: L.capsule.ask, rows: 3 }), seal = make("button", { textContent: L.capsule.seal }), skip = make("button", { type: "button", textContent: kept ? L.capsule.goOn : L.capsule.skip });
    field.setAttribute("aria-label", L.capsule.ask); seal.disabled = true; field.oninput = () => { seal.disabled = !field.value.trim(); };
    form.append(make("div", { className: "slip" }, field), make("div", { className: "pocket", innerHTML: `<b>${L.capsule.stamp}</b>` }), make("div", { className: "choose" }, skip, seal), make("small", { textContent: L.capsule.note }));
    if (kept) { form.classList.add("done"); form.lastChild.textContent = L.capsule.kept; seal.textContent = L.capsule.again; seal.disabled = false; }
    skip.onclick = () => turn(at + 1);
    form.onsubmit = (e) => { e.preventDefault(); if (form.classList.contains("done")) { form.classList.remove("done"); seal.textContent = L.capsule.seal; seal.disabled = true; field.focus(); return; }
      if (!field.value.trim() || form.classList.contains("sealed")) return; capsuleLine.keep(field.value.trim()); field.blur(); form.classList.add("sealed"); later(() => { form.classList.add("launch"); state.fly = tick.currentTime / 1000 + .15; }, 1.9); later(() => turn(at + 1), 3); };
    return form;
  }

  // ---- In and out.
  function open(k = 0) {
    if (box.classList.contains("on")) return; hold(true); stage.classList.add("reading"); box.classList.add("on"); sea.begin(); if (k) { box.classList.add("open"); lay(k); }
  }
  const sealed = () => !box.classList.contains("open") && !box.classList.contains("unseal"), unseal = () => { box.classList.add("unseal"); later(() => { box.classList.add("open"); lay(0); }, still.matches ? .05 : 1.3); };
  function shut() { quiet(); hush(); clearTimeout(turning); turning = 0; sheet.classList.remove("away"); sea.end(); frozen = null; box.classList.remove("on", "open", "unseal"); stage.classList.remove("reading"); art.replaceChildren(); hold(false); }
  for (const kind of ["pointerdown", "pointerup", "pointermove"]) box.addEventListener(kind, (e) => e.stopPropagation());
  box.addEventListener("pointermove", (e) => { const r = stage.getBoundingClientRect(); sea.point((e.clientX - r.left) / r.width * 2 - 1, (e.clientY - r.top) / r.height * 2 - 1); });
  box.addEventListener("pointerdown", (e) => { if (e.target.closest("button,textarea,form,a")) return; pressed = performance.now(); freeze(); });
  for (const kind of ["pointerup", "pointercancel"]) addEventListener(kind, () => { if (pressed) { pressed = performance.now() - pressed > 260 ? -1 : 0; thaw(); } }, true);
  document.addEventListener("visibilitychange", () => { if (box.classList.contains("on")) document.hidden ? freeze() : thaw(); });
  box.addEventListener("click", (e) => { const rested = pressed < 0; pressed = 0; if (rested || e.target.closest("button,textarea,form,a")) return; if (sealed()) { unseal(); return; } if (!box.classList.contains("open")) return; const r = stage.getBoundingClientRect(); if ((e.clientX - r.left) / r.width < .3) turn(at - 1); else on(); });
  close.onclick = leave.onclick = shut;
  addEventListener("keydown", (e) => { if (!box.classList.contains("on")) return; if (e.key === "Escape") { shut(); return; } if (e.target.closest?.("textarea,button,a")) return; if (!box.classList.contains("open")) { if (sealed() && ["ArrowRight", " ", "Enter"].includes(e.key)) { e.preventDefault(); unseal(); } return; } if (e.key === " ") { e.preventDefault(); frozen ? thaw() : freeze(); } else if (e.key === "ArrowLeft") turn(at - 1); else if (["ArrowRight", "Enter"].includes(e.key)) { e.preventDefault(); on(); } });
  /** One moment of one sheet, standing still, to look at. */
  const seek = (k, t) => { if (!box.classList.contains("on")) open(k); box.classList.add("open"); lay(k); hush(); frozen = null; box.getAnimations({ subtree: true }).forEach((a) => { a.pause(); if (a === tick || !timers.includes(a)) a.currentTime = t * 1000; }); if (clock) clock.currentTime = t * 1000; sea.settle(); };
  return { open, seek, get state() { return { open: box.classList.contains("on"), at, all, struck, paused: !!frozen, kept: capsuleLine.kept }; } };
}
