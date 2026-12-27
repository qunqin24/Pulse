// The film. Every picture is made from the time alone (`draw(t)`), so it can be paused, sought and saved frame by frame.
(() => {
const data = JSON.parse(document.getElementById("data").textContent), { words, app, accounts } = data;
const LENGTH = 132, $ = (selector, root = document) => root.querySelector(selector), $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
const stage = $("#stage");
/** Shadows the window's own for the robots' painter: the stage is scaled, which `clientWidth` does not tell. */
let devicePixelRatio = 1;

// MARK: From the website and the app (build.py)
/*{{PANEL}}*/
/*{{ROBOTS}}*/

// MARK: Time
const part = (t, at, length) => clamp((t - at) / length, 0, 1);
const mix = (a, b, k) => a + (b - a) * k;
const out = (k) => 1 - (1 - k) ** 4, into = (k) => k * k * k, both = (k) => k < .5 ? 4 * k ** 3 : 1 - (2 - 2 * k) ** 3 / 2;
/** SwiftUI's spring(response:dampingFraction:) from 0 to 1, `t` seconds after it started. */
const spring = (t, response = .5, damping = .8) => {
  if (t <= 0) return 0;
  const w = 2 * Math.PI / response, d = w * Math.sqrt(1 - damping ** 2);
  return 1 - Math.exp(-damping * w * t) * (Math.cos(d * t) + damping * w / d * Math.sin(d * t));
};
/** A spring sent to one value after another: [[when, value], …], starting at `from`. */
const track = (t, from, keys, response, damping) => keys.reduce(([value, last], [at, next]) => [value + (next - last) * spring(t - at, response, damping), next], [from, from])[0];
/** The same numbers in the same order on every run. */
const seeded = (seed) => () => { seed = seed + 0x6D2B79F5 | 0; let n = Math.imul(seed ^ seed >>> 15, 1 | seed); n = n + Math.imul(n ^ n >>> 7, 61 | n) ^ n; return ((n ^ n >>> 14) >>> 0) / 2 ** 32; };

const style = (element, name, value) => { const kept = element.kept ??= {}; if (kept[name] !== value) element.style.setProperty(name, kept[name] = value); };
const show = (element, on) => { style(element, "display", on ? "" : "none"); return on; };
const text = (element, value) => { if (element.said !== value) element.textContent = element.said = value; };
/** A line comes up at `at` and, if `gone` is given, leaves upwards. */
const rise = (element, t, at, gone = Infinity, length = .6) => {
  const k = out(part(t, at, length)), away = into(part(t, gone, .35));
  style(element, "transform", `translateY(${(110 * (1 - k) - 110 * away).toFixed(2)}%)`);
  style(element, "clip-path", `inset(${(114 * away - 6).toFixed(2)}% -12% ${(114 * (1 - k) - 6).toFixed(2)}% -12%)`);
};
const move = (element, x, y, scale = 1, turn = 0) => style(element, "transform", `translate(${x.toFixed(2)}px, ${y.toFixed(2)}px) scale(${scale.toFixed(4)}) rotate(${turn.toFixed(3)}deg)`);

// MARK: What is on the stage
for (const element of $$("[data-w]")) element.textContent = words[element.dataset.w];
const mark = (name) => `<svg><use href="#${name}"/></svg>`;
const size = { W: 1920, H: 1080 };

const lines = $("#stop .lines");
lines.innerHTML = `<div><i>›</i><span class="typed"></span><b class="caret"></b></div>`
  + ["step1", "step2", "step3"].map((key) => `<div class="step"><i>✓</i>${words[key]}</div>`).join("")
  + `<div class="step bar"><em style="font-style:normal"><i>●</i>${words.step4}</em><span><b></b></span></div><div class="step off">${words.stopped}</div>`;
const steps = $$(".step", lines);

const NAMES = Object.fromEntries(data.services), others = ["kimi", "grok", "deepseek", "windsurf", "kiro"].filter((icon) => NAMES[icon]);
const pages = [...accounts.map(({ icon, name, limits }) => ({ icon, name, used: limits[0].used })), ...others.map((icon, i) => ({ icon, name: NAMES[icon], used: [64, 12, 47, 71, 33][i] }))];
const PLACES = [[.36, .3, -1], [.62, .45, 1], [.4, .62, -1.4], [.7, .24, 1.6], [.55, .7, .6], [.2, .5, -2], [.78, .62, 2], [.3, .22, 1], [.5, .45, -.8], [.22, .74, 1.4]];
const POPS = [9.5, 10, 10.5, 11, 11.5, 12, 12.25, 12.5, 12.75, 13];
$("#flying").innerHTML = pages.map(({ icon, name, used }, i) => `<div class="window usage"><header>${mark(icon)}<b>${name}</b><i class="buttons"></i></header><div class="in"><h2>${words.page}</h2>${[
  `<div class="bone" style="width:52%"></div><p><span>${name}</span><b>${used}% ${words.page_used}</b></p><div class="meter"><i style="width:${used}%"></i></div><div class="bone" style="width:80%;margin-top:44px"></div><div class="bone" style="width:66%"></div>`,
  `<div class="side"><svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="16"/><circle cx="18" cy="18" r="16" pathLength="100" stroke-dasharray="${used} 100" transform="rotate(-90 18 18)"/></svg><div><b>${used}%</b><div class="bone" style="width:90%"></div><div class="bone" style="width:60%"></div></div></div>`,
  `<div class="columns">${[38, 62, 30, 84, 55, 71, 46, 90, 64, 40, 76, used].map((h) => `<i style="height:${h}%"></i>`).join("")}</div><p><span class="bone" style="width:240px;margin:6px 0"></span><b>${used}% ${words.page_used}</b></p>`,
][i % 3]}</div></div>`).join("");
const windows = $$("#flying .window");

const seats = $("#bots .row");
seats.innerHTML = accounts.map(() => `<div class="seat"><canvas></canvas></div>`).join("");
$("#services .grid").innerHTML = data.services.map(([icon, name]) => `<div>${mark(icon)}<span>${name}</span></div>`).join("");
const cells = $$("#services .grid div");
$("#services .count b").textContent = cells.length;
text($("#tokens .facts p"), words.tokens_clients.replace("{n}", data.clients));
const [first, second] = accounts;
const TOASTS = $$("#alert .toast");
text($("b", TOASTS[1]), first.name); text($("span", TOASTS[1]), app[first.limits[0].title]); text($("p", TOASTS[1]), app["This limit has reset."]);
text($("#alert .toast span"), app[second.limits[0].title]);
text($("#alert .toast p"), `${app["%@ used."].replace("%@", `${second.limits[0].used}%`)}${document.documentElement.lang === "en" ? " " : ""}${app["Resets %@"].replace("%@", words.alert_time)}`);

// MARK: The panel, docked to the right as in site/panel.js
const S = 1.7, panel = $("#panel"), rail = $(".rail", panel), card = $(".card", panel);
const levels = (used) => used < 50 ? "good" : used < 75 ? "caution" : "warning";
const STEP = RING + GAP + LABEL, RAIL_LENGTH = 2 * END + accounts.length * STEP - GAP, CARD_HEIGHT = 36 + 19 + 2 * 62;
const centre = (index) => END + index * STEP + RING / 2 - RAIL_LENGTH / 2;
rail.style.cssText = `width:${RAIL * S}px;height:${RAIL_LENGTH * S}px;top:${-RAIL_LENGTH * S / 2}px`;
card.style.height = `${CARD_HEIGHT * S}px`;
const RINGS = '<circle cx="18" cy="18" r="18"/><circle class="arc" cx="18" cy="18" r="18" pathLength="100" transform="rotate(-90 18 18)"/>';
$(".rings", rail).innerHTML = accounts.map(({ icon, limits }, i) => `<div class="ring ${levels(limits[0].used)}" style="top:${(END + i * STEP) * S}px"><svg viewBox="0 0 36 36">${RINGS}<use href="#${icon}" x="8" y="8" width="20" height="20"/></svg><canvas></canvas><span>${100 - limits[0].used}%</span></div>`).join("");
const rings = $$(".ring", rail).map((ring) => ({ ring, arc: $(".arc", ring), mark: $("use", ring), robot: $("canvas", ring) }));
const saturday = new Intl.DateTimeFormat(document.documentElement.lang, { weekday: "short" }).format(new Date(2027, 0, 2));
const RESETS = [["18:40", `${saturday} 09:00`], [words.alert_time, "20:40"]];
const bodies = [first, second].map(({ icon, name, limits }, i) => `<h3>${mark(icon)}${name}</h3>${limits.map(({ title, used }, k) => `<div class="limit ${levels(used)}">${app[title]}<div class="meter"><i style="width:${100 - used}%"></i></div><p><b>${app["%@ left"].replace("%@", `${100 - used}%`)}</b><small>${app["Resets %@"].replace("%@", RESETS[i][k])}</small></p></div>`).join("")}`);

const CHOICES = [[21, 0], [23, 1]];
function drawPanel(t) {
  const here = (t >= 14 && t < 34) || t >= 57.5;
  if (!show(panel, here)) return;
  const slid = t < 34 ? 0 : 24 * (1 - out(part(t, 57.5, .5)));
  style(panel, "transform", `translateX(${slid.toFixed(2)}px)`);
  const open = Math.max(track(t, 0, [[14, 1], [33.2, 0], [60, 1]], .42, .82), 0);
  const w = FOLDED.width + (RAIL - FOLDED.width) * open, h = FOLDED.length + (RAIL_LENGTH - FOLDED.length) * open;
  $("path", rail).setAttribute("d", `M${railPoints(w, h, open).map(([x, y]) => `${((RAIL - w + x) * S).toFixed(2)} ${((y + (RAIL_LENGTH - h) / 2) * S).toFixed(2)}`).join("L")}Z`);
  rings.forEach(({ ring, arc, mark, robot }, i) => {
    const lands = t < 40 ? 14.75 + i * .125 : 60.25 + i * .09, value = clamp((100 - accounts[i].limits[0].used) * spring(t - lands, .7, .8), 0, 100);
    style(ring, "opacity", (part(open, .6, .35) * part(t, lands - .12, .12)).toFixed(3));
    style(arc, "stroke-dasharray", `${value.toFixed(2)} 200`); style(arc, "opacity", value > .2 ? "1" : "0");
    const lives = t >= 29.5 + i * .12 && t < 40;
    style(mark, "display", lives ? "none" : "inline"); style(robot, "display", lives ? "block" : "none");
    if (lives) drawRobot(robot, i, t, ...lifeOf(i, t, 1));
  });
  // The wide cover has room for the card, open on the second account.
  const shown = /wide|tall/.test(document.body.className) ? 1 : part(t, 21.1, .14) * (1 - part(t, 25, .14)), chosen = t < 23.11 ? 0 : 1;
  if (!show(card, shown > 0)) return;
  if (card.chosen !== chosen) { $(".body", card).innerHTML = bodies[chosen]; card.chosen = chosen; }
  style($(".body", card), "opacity", (t < 23.11 ? 1 - part(t, 23, .11) : part(t, 23.11, .14)).toFixed(3));
  const room = size.H / 2 / S - 10, place = (index) => clamp(centre(index) - CARD_HEIGHT / 2, -room, room - CARD_HEIGHT);
  const start = track(t, place(0), [[23, place(1)]], .28, .84), tip = track(t, centre(0), [[23, centre(1)]], .28, .84);
  style(card, "opacity", shown.toFixed(3));
  move(card, (-CLEAR - CARD.width) * S, start * S);
  $("path", card).setAttribute("d", cardPath(CARD.width, CARD_HEIGHT, tip - start, "right", S));
}

// MARK: Robots
const figures = new Map();
for (const definition of [...OpenBotAvatar.examples, ...data.figures]) { const checked = OpenBotAvatar.validateAvatar(definition); if (checked.ok) figures.set(checked.value.id, checked.value); }
/** Codex has run out and comes back at 31.5; the others work or rest. */
const lifeOf = (index, t, room) => index === 1 ? (t < 31.5 ? ["spent", room] : ["reset", room, 31.5, "spent"]) : [index % 2 ? "idle" : "working", room];
function drawRobot(canvas, index, t, name, room, since = 29, was = null) {
  const [state, mood] = MOODS[name], { figure, color } = accounts[index].robot, age = Math.max(t - since, 0);
  const from = was && age < .5 ? { from: { state: MOODS[was][0], mood: MOODS[was][1], age: 2 }, t: both(age / .5) } : undefined;
  paint(canvas, OpenBotAvatar.liveFrame(figures.get(figure), { time: t + index * 3.7, state, mood, stateAge: age, motionBlend: from, gaze: undefined, reducedMotion: false, size: 100, color }), room, figures.get(figure), null);
}

// MARK: Stars and squares
const sky = $("#sky"), squares = $("#tokens canvas");
const sheet = (canvas) => { const { W, H } = size, w = Math.round(W * devicePixelRatio), h = Math.round(H * devicePixelRatio); if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; } const c = canvas.getContext("2d"); c.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0); c.clearRect(0, 0, W, H); return c; };
const STARS = 700;
/** Exactly 700 places on a grid inside the letters, round the middle of 0, 0. */
function letters(word, font, wide) {
  const canvas = document.createElement("canvas"), W = canvas.width = 1700, H = canvas.height = 620, c = canvas.getContext("2d", { willReadFrequently: true }), family = getComputedStyle(document.body).fontFamily;
  c.font = `800 ${font}px ${family}`; c.letterSpacing = "8px"; const k = Math.min(wide / c.measureText(word).width, 1);
  c.font = `800 ${font * k}px ${family}`; c.textAlign = "center"; c.textBaseline = "middle"; c.fillText(word, W / 2, H / 2);
  const { data: pixels } = c.getImageData(0, 0, W, H), inside = (gap) => { const found = []; for (let y = gap / 2; y < H; y += gap) for (let x = gap / 2; x < W; x += gap) if (pixels[(Math.floor(y) * W + Math.floor(x)) * 4 + 3] > 128) found.push([x - W / 2, y - H / 2]); return found; };
  let gap = 30; while (inside(gap).length < STARS) gap -= .1;
  const found = inside(gap), random = seeded(5); while (found.length > STARS) found.splice(Math.floor(random() * found.length), 1);
  return { found, gap };
}
const shuffled = (list, seed) => { const random = seeded(seed), copy = [...list]; for (let i = copy.length - 1; i > 0; i--) { const k = Math.floor(random() * (i + 1)); [copy[i], copy[k]] = [copy[k], copy[i]]; } return copy; };
const count = letters("700+", 560, 1500), windowsWord = letters("Windows", 460, 1560);
const random = seeded(24), stars = shuffled(count.found, 1).map((home, i) => ({ home, then: null, x: random() * 1.3 - .65, y: random() * 1.3 - .65, late: random(), turn: random() * 6, size: .7 + random() * .6 }));
shuffled(windowsWord.found, 2).forEach((place, i) => { stars[i].then = place; });
const starShape = new Path2D(Array.from({ length: 10 }, (_, i) => { const r = i % 2 ? .48 : 1, a = Math.PI * (i / 5 - .5); return `${i ? "L" : "M"}${Math.cos(a) * r} ${Math.sin(a) * r}`; }).join("") + "Z");
function drawSky(t) {
  if (!show(sky, t >= 49 && t < 58.2)) return;
  const c = sheet(sky), { W, H } = size;
  for (const star of stars) {
    const come = both(part(t, 49.4 + star.late * .9, 1.3)), go = both(part(t, 53.5 + star.late * .6, 1.1)), burst = t - 56;
    let x = mix(star.x * W, star.home[0], come), y = mix(star.y * H, star.home[1], come), r = mix(4.5 * star.size, count.gap * .5, come);
    // On the way from one word to the next they swing out, each to its own side.
    const swing = Math.sin(go * Math.PI) * 190; x = mix(x, star.then[0], go) + Math.cos(star.turn) * swing; y = mix(y, star.then[1], go) + Math.sin(star.turn) * swing * .7; r = mix(r, windowsWord.gap * .5, go);
    let alpha = part(t, 49 + star.late * .4, .5), turn = (1 - come) * star.turn + Math.sin(go * Math.PI) * star.turn;
    if (burst > 0) { const far = 1 - Math.exp(-burst * 3.2); x += (star.then[0] * 1.1 + Math.cos(star.turn) * 520) * far; y += (star.then[1] * 2.6 + Math.sin(star.turn) * 420) * far + 520 * burst * burst; alpha = 1 - part(burst, .8 + star.late * .6, .7); turn += burst * 4 * (star.late - .5); r *= 1.25; }
    if (alpha <= 0) continue;
    c.save(); c.globalAlpha = alpha; c.fillStyle = burst > 0 ? "#1b1b1e" : "#c8f03c"; c.translate(W / 2 + x, H / 2 - 20 + y); c.rotate(turn); c.scale(r, r); c.fill(starShape); c.restore();
  }
}

const HEAT = ["#2a2a2d", "#3f4d12", "#6d8717", "#9dc41a", "#c8f03c"], year = (() => { const random = seeded(77); return Array.from({ length: 371 }, (_, i) => { const week = Math.floor(i / 7), day = i % 7, busy = .35 + .4 * Math.sin(week / 6.5) ** 2 + week / 150; const v = random() < (day === 0 || day === 6 ? .45 : .1) ? 0 : busy * (.45 + random() * .8); return Math.min(4, Math.ceil(v * 3.6)); }); })();
function drawYear(t) {
  const c = sheet(squares), cell = 26, step = 32, left = 120, top = 512;
  year.forEach((heat, i) => {
    const week = Math.floor(i / 7), day = i % 7, k = spring(t - 39.15 - week * .026 - day * .02, .45, .72), lit = part(t, 39.5 + week * .038 + day * .015, .3);
    if (k <= 0) return;
    const s = cell * k, x = left + week * step + cell / 2, y = top + day * step + cell / 2;
    for (const [colour, alpha] of [[HEAT[0], 1], [HEAT[heat], lit]]) { c.globalAlpha = alpha; c.fillStyle = colour; c.beginPath(); c.roundRect(x - s / 2, y - s / 2, s, s, 6 * k); c.fill(); }
  });
  c.globalAlpha = 1;
}

// MARK: The scenes
const all = Object.fromEntries(["detail", "tints", "pace", "dock", "pair", "split", "trends", "table", "review", "more", "stop", "pages", "flying", "meet", "read", "alert", "bots", "services", "tokens", "own", "ends", "soon"].map((id) => [id, $(`#${id}`)]));
const kept = new Map(), row = (id, selector) => { const key = id + selector; if (!kept.has(key)) kept.set(key, $$(selector, all[id])); return kept.get(key); };
const taskbar = $("#taskbar"), pointer = $("#pointer"), caption = $("#note"), paper = $("#paper"), lime = $("#lime");
const middle = () => size.H / 2;

// MARK: The scenes in between
const TINTS = ["rgb(0 200 122)", "rgb(255 184 20)", "rgb(255 79 66)"];
/** 13:40 to 18:40 across, 0 to 100% up: 64% used after two and a half hours runs out after 3.906 of the five. */
const CHART = { x: (hours) => hours / 5 * 1400, y: (used) => 440 - used * 3.9 }, USED = [[0, 0], [.4, 6], [.7, 17], [1.1, 22], [1.5, 39], [1.9, 45], [2.2, 58], [2.5, 64]], SPENT = 100 / 25.6;
$("svg", all.pace).innerHTML = (() => {
  const { x, y } = CHART, at = ([h, v]) => `${x(h).toFixed(1)} ${y(v).toFixed(1)}`, curve = `M${USED.map(at).join("L")}`;
  return `<path d="M0 ${y(100)}H1400" stroke="#c9c9c2" stroke-width="3" stroke-dasharray="4 12" stroke-linecap="round"/><path d="M0 ${y(0)}H1400" stroke="#c9c9c2" stroke-width="3"/><text x="0" y="${y(100) - 20}" fill="#6e6e68">100%</text>`
    + `<clipPath id="so-far"><rect x="-20" y="-60" width="0" height="600"/></clipPath><g clip-path="url(#so-far)"><path d="${curve}L${x(2.5)} ${y(0)}L0 ${y(0)}Z" fill="#c8f03c" opacity=".55"/><path d="${curve}" fill="none" stroke="#1b1b1e" stroke-width="9" stroke-linejoin="round" stroke-linecap="round"/></g>`
    + `<g class="now"><circle cx="${x(2.5)}" cy="${y(64)}" r="17" fill="#1b1b1e" stroke="#f5f5f1" stroke-width="6"/><text x="${x(2.5) + 34}" y="${y(64) + 46}" font-weight="600" fill="#1b1b1e">${words.pace_used}</text><text x="${x(2.5)}" y="${y(0) + 50}" text-anchor="middle" fill="#6e6e68">${words.pace_now}</text></g>`
    + `<clipPath id="ahead"><rect x="${x(2.5)}" y="-60" width="0" height="600"/></clipPath><path clip-path="url(#ahead)" d="M${at([2.5, 64])}L${at([SPENT, 100])}" stroke="#ff4f42" stroke-width="9" stroke-dasharray="2 22" stroke-linecap="round"/>`
    + `<g class="spent"><circle cx="${x(SPENT)}" cy="${y(100)}" r="17" fill="#ff4f42" stroke="#f5f5f1" stroke-width="6"/><text x="${x(SPENT)}" y="${y(100) - 40}" text-anchor="middle" font-size="46" font-weight="700" fill="#e0382c">${words.pace_out}</text></g>`
    + `<g class="reset"><path d="M1400 ${y(100)}V${y(0)}" stroke="#1b1b1e" stroke-width="3"/><text x="1400" y="${y(0) + 50}" text-anchor="middle" fill="#6e6e68">${words.pace_reset}</text></g>`;
})();
const pace = { soFar: $("#so-far rect"), ahead: $("#ahead rect"), now: $(".now", all.pace), spent: $(".spent", all.pace), reset: $(".reset", all.pace) };

$(".rings", all.dock).innerHTML = $(".rings", rail).innerHTML;
const roaming = $$(".ring", all.dock), roamingLabels = roaming.map((ring) => $("span", ring)), roamer = $(".body path", all.dock);
for (const ring of roaming) ring.style.top = "0";
/** Where the panel is from when on, and how far open. Lying along an edge the app leaves the figures out and the rings are 66 apart. */
const EDGES = [[0, "right"], [1.25, "left"], [2.25, "top"], [3.25, "bottom"], [7, "right"]], OPENS = [[.95, 0], [1.25, 1], [1.95, 0], [2.25, 1], [2.95, 0], [3.25, 1], [4.75, 0], [7.25, 1]];
function drawDock(u) {
  const { W, H } = size, edge = EDGES.findLast(([at]) => u >= at)[1], open = clamp(track(u, 1, OPENS, .3, .86), 0, 1.05), upright = edge === "left" || edge === "right";
  const step = upright ? STEP : RING + GAP, whole = upright ? RAIL_LENGTH : 2 * END + accounts.length * step - GAP, w = FOLDED.width + (RAIL - FOLDED.width) * open, h = FOLDED.length + (whole - FOLDED.length) * open;
  const place = (x, y) => { const deep = (w - x) * S, along = (y - h / 2) * S; return { right: [W - deep, H / 2 + along], left: [deep, H / 2 + along], top: [W / 2 + along, deep], bottom: [W / 2 + along, H - deep] }[edge]; };
  roamer.setAttribute("d", `M${railPoints(w, h, open).map(([x, y]) => place(x, y).map((n) => n.toFixed(2)).join(" ")).join("L")}Z`);
  roaming.forEach((ring, i) => {
    const along = (END + i * step - whole / 2) * S, near = 14 * S, box = RAIL * S;
    const [x, y] = { right: [W - box, H / 2 + along], left: [0, H / 2 + along], top: [W / 2 + along - near, near], bottom: [W / 2 + along - near, H - near - RING * S] }[edge];
    move(ring, x, y); style(ring, "opacity", part(open, .6, .35).toFixed(3)); style(roamingLabels[i], "display", upright ? "" : "none");
    const arc = $(".arc", ring); style(arc, "stroke-dasharray", `${100 - accounts[i].limits[0].used} 200`);
  });
}

const pairs = [[words.pair_a, 64], [words.pair_b, 36]];
$(".row", all.pair).innerHTML = pairs.map(([label]) => `<div><svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="16"/><circle class="arc" cx="18" cy="18" r="16" pathLength="100" transform="rotate(-90 18 18)"/><use href="#${second.icon}" x="10" y="10" width="16" height="16"/></svg><b></b>${label}</div>`).join("");
const pairRings = $$(".row div", all.pair);

/** The website's example, scaled to this film's total. Tokens are in units of a hundred million, money in dollars. */
const spend = (() => {
  const { agents, models, projects, sessions } = data.spend, total = parseFloat(words.tokens_total) / agents.reduce((sum, { tokens }) => sum + tokens, 0), agentOf = (name) => agents.find((each) => each.name === name), joined = document.documentElement.lang === "en" ? ", " : "、";
  const gather = (list) => {
    const by = new Map();
    for (const { name, agent, share, icon, sessions: count = 0 } of list) { const { tokens, rate } = agentOf(agent), used = tokens * share * total, one = by.get(name) ?? { name, icon, used: 0, cost: 0, count: 0, from: [] }; one.used += used; one.cost += used * 100 * rate; one.count += count; one.from.push(agent); by.set(name, one); }
    return [...by.values()].sort((a, b) => b.used - a.used).slice(0, 5);
  };
  return {
    agent: gather(agents.map(({ name, icon }) => ({ name, icon, agent: name, share: 1 }))).map((one) => ({ ...one, under: agentOf(one.name).model })),
    model: gather(models).map((one) => ({ ...one, under: one.from.join(joined) })),
    project: gather(projects).map((one) => ({ ...one, under: `${one.from.join(joined)} · ${words.split_sessions.replace("{n}", one.count * 12)}` })),
    session: sessions.map((one, i) => ({ name: data.sessions[i], icon: agentOf(one.agent).icon, under: `${one.agent} · ${one.project}`, used: one.tokens / 100, cost: one.tokens * agentOf(one.agent).rate })).sort((a, b) => b.used - a.used).slice(0, 5),
  };
})();
const amount = (used) => used >= 1 ? `${used.toFixed(1)} ${words.unit_big}` : `${Math.round(used * 1e4).toLocaleString("en")} ${words.unit_small}`, dollars = (cost) => `$${cost < 100 ? cost.toFixed(2) : Math.round(cost).toLocaleString("en")}`;
const SPLITS = ["agent", "model", "project", "session"], TURNS = [.75, 2.5, 4.5, 6.5];
$(".tabs", all.split).innerHTML = SPLITS.map((key) => `<span>${words[`split_${key}`]}</span>`).join("");
$(".all", all.split).innerHTML = SPLITS.map((key) => `<div class="rows">${spend[key].map(({ name, icon, under }) => `<div${icon ? "" : ' class="plain"'}>${icon ? mark(icon) : ""}<strong>${name}<small>${under}</small></strong><i></i><span></span><b></b></div>`).join("")}</div>`).join("");
const splitTabs = $$(".tabs span", all.split), splits = $$(".rows", all.split).map((rows) => ({ rows, lines: $$("div", rows).map((line) => ({ line, bar: $("i", line), used: $("span", line), cost: $("b", line) })) }));

const top = spend.model[0], TRENDS = [["speed", "#ff9b3d", 11, .5, .3], ["first", "#d56be8", 23, .35, .28], ["cache", "#2fcfc4", 37, .72, .22], ["used", "#c8f03c", 51, .45, .42]];
$(".crumb", all.trends).innerHTML = `${mark(top.icon)}${top.name}<span>${words.trends_span}</span>`;
$(".charts", all.trends).innerHTML = TRENDS.map(([key, colour, seed, level, swing]) => {
  const random = seeded(seed), points = Array.from({ length: 24 }, (_, i) => [i / 23 * 760, 146 * (1 - clamp(level + swing * (random() * 2 - 1), .04, 1))]);
  const line = points.map(([x, y], i) => { if (!i) return `M${x} ${y.toFixed(1)}`; const [a, b] = points[i - 1], half = ((a + x) / 2).toFixed(1); return `C${half} ${b.toFixed(1)} ${half} ${y.toFixed(1)} ${x.toFixed(1)} ${y.toFixed(1)}`; }).join("");
  return `<div>${words[`trend_${key}`]}<span>${words[`trend_${key}_v`] ?? amount(top.used / 9)}</span><svg viewBox="0 0 760 146"><path d="${line}" stroke="${colour}" pathLength="1" stroke-dasharray="0 2"/></svg></div>`;
}).join("");
const trends = $$(".charts div", all.trends).map((box) => ({ box, line: $("path", box) }));

const TABLE = (() => { const random = seeded(8), day = new Intl.DateTimeFormat(document.documentElement.lang, { month: "long", day: "numeric" }); return Array.from({ length: 7 }, (_, i) => { const at = new Date(2026, 11, 26 - i), used = (at.getDay() % 6 ? .52 : .14) * (.75 + random() * .6), input = used * (.055 + random() * .02), written = used * (.008 + random() * .004); return [day.format(at), amount(input), amount(used - input - written), amount(written), amount(used), dollars(used * 100 * .4)]; }); })();
$(".days", all.table).innerHTML = [words.table_heads, ...TABLE].map((cells) => `<div>${cells.map((cell) => `<span>${cell}</span>`).join("")}</div>`).join("");
const tableRows = $$(".days div", all.table);
$(".list", all.more).innerHTML = words.more_list.map((each) => `<p>${each}</p>`).join("");
const moreRows = $$(".list p", all.more);

// The detailed card of the first account, as the app draws it with segmented bars. What the limits are worth, the spans and the calendar's total agree with each other.
const detail = { card: $(".card", all.detail), body: $(".body", all.detail), list: $$("li", all.detail), S: 2, WORTH: [48, 372], SPANS: [["Today", .52], ["7 days", 1.7], ["31 days", 7.2]] };
{
  const { icon, name, plan, limits, agent } = first, { rate, cache, model } = data.spend.agents.find((each) => each.name === agent), ticks = Math.floor((CARD.width - 36 + 2) / 4.5), random = seeded(19);
  const days = Array.from({ length: 31 }, (_, i) => i === 30 ? 1 : (i % 7 === 2 || i % 7 === 3 ? .16 : .55) * (.6 + random() * .8)), share = data.spend.models.find((each) => each.agent === agent && each.name === model).share;
  detail.body.innerHTML = `<div class="part"><h3>${mark(icon)}${app["%@ Usage"].replace("%@", name)}<small>${plan}</small></h3><p class="read">${app["Updated %@"].replace("%@", words.detail_ago)}</p></div>`
    + limits.map(({ title, used }, i) => `<div class="limit ${levels(used)}"><div class="part" data-part="0">${app[title]}<div class="ticks">${Array.from({ length: ticks }, (_, k) => `<i${k < Math.round((100 - used) / 100 * ticks) ? ' class="lit"' : ""}></i>`).join("")}</div><p><b>${app["%@ left"].replace("%@", `${100 - used}%`)}</b><small>${app["Resets %@"].replace("%@", RESETS[0][i])}</small></p></div><div class="part" data-part="1" style="padding-top:calc(6px * var(--s))"><p>${app["Estimated value %@ · %@ used"].replace("%@", `$${detail.WORTH[i]}`).replace("%@", dollars(detail.WORTH[i] * used / 100))}</p><p>${app["Expected to last the window"]}</p></div></div>`).join("")
    + `<div class="mac"><div class="part" data-part="2"><h4>${app["On this Mac"]}</h4><div class="spans">${detail.SPANS.map(([title, used]) => `<div><span>${app[title]}</span><b>${amount(used)}</b><span>${dollars(used * 100 * rate)}</span></div>`).join("")}</div><div class="chart">${days.map((day) => `<i style="height:${(day * 100).toFixed(1)}%"></i>`).join("")}</div></div>`
    + `<div class="part" data-part="3">${[["Top model", `${model} · ${Math.round(share * 100)}%`], ["Cache hit rate", `${cache}%`]].map(([title, value]) => `<div class="row"><span>${app[title]}</span><b>${value}</b></div>`).join("")}</div></div>`;
  detail.parts = $$(".part", detail.body); detail.bars = $$(".chart i", detail.body);
}

$(".prints", all.review).innerHTML = data.review.map((source) => `<img alt="" src="${source}">`).join("");
const prints = $$(".prints img", all.review), LIES = [[-150, -7], [40, 3], [-60, -3], [90, 6]];

function drawBetween(name, u, OY) {
  if (show(all.tints, name === "tints")) {
    const value = track(u, 100, [[.1, 62], [2.1, 38], [4.1, 11]], .7, .9), level = u < 2.1 ? 0 : u < 4.1 ? 1 : 2, arc = $(".arc", all.tints), leaving = into(part(u, 5.7, .3));
    style(arc, "stroke-dasharray", `${value.toFixed(2)} 200`); style(arc, "stroke", TINTS[level]); text($("b", all.tints), `${Math.round(value)}%`);
    [...row("tints", ".line")].forEach((line, i) => { rise(line, u, .1 + i * 2, 5.65); style(line, "opacity", (level > i ? 1 - .72 * part(u, 2.1 + i * 2, .3) : 1).toFixed(3)); });
    for (const element of [arc.parentNode, $("b", all.tints)]) style(element, "opacity", (part(u, .05, .2) * (1 - leaving)).toFixed(3));
  }
  if (show(all.pace, name === "pace")) {
    [...row("pace", ".line")].forEach((line, i) => rise(line, u, .1 + i * .5, 5.65));
    const { x } = CHART, grow = both(part(u, .9, 1.1)), further = both(part(u, 2.35, .7));
    pace.soFar.setAttribute("width", (20 + x(2.5) * grow).toFixed(1)); pace.ahead.setAttribute("width", (x(SPENT - 2.5) * further).toFixed(1));
    style(pace.now, "opacity", part(u, 1.95, .15).toFixed(3)); style(pace.spent, "opacity", part(u, 3.1, .12).toFixed(3)); style(pace.reset, "opacity", part(u, .6, .3).toFixed(3));
    style($("svg", all.pace), "opacity", (part(u, .3, .3) * (1 - part(u, 5.65, .3))).toFixed(3));
  }
  if (show(all.dock, name === "dock")) {
    style($(".wipe", all.dock), "clip-path", `inset(0 0 0 ${(100 * (1 - both(part(u, 0, .6)))).toFixed(3)}%)`);
    const [where, folds] = row("dock", ".line"); rise(where, u, .45, 4.4); rise(folds, u, 4.75, 7.65); drawDock(u);
  }
  if (show(all.pair, name === "pair")) {
    [...row("pair", ".line")].forEach((line, i) => rise(line, u, [0, .5, 1][i]));
    pairRings.forEach((ring, i) => { const at = .5 + i * .5, value = clamp(pairs[i][1] * spring(u - at, .7, .85), 0, 100), k = spring(u - at, .45, .65); style(ring, "transform", `scale(${(.7 + .3 * k).toFixed(4)})`); style(ring, "opacity", part(u, at, .1).toFixed(2)); style($(".arc", ring), "stroke-dasharray", `${value.toFixed(2)} 200`); text($("b", ring), `${Math.round(value)}%`); });
  }
  if (show(all.detail, name === "detail")) {
    const { card, body, list, parts, bars, S: big } = detail, at = u < 1.1 ? -1 : u < 2.6 ? 0 : u < 4.1 ? 1 : u < 5.6 ? 2 : 3, since = u - [1.1, 2.6, 4.1, 5.6][Math.max(at, 0)], away = into(part(u, 7.65, .3));
    if (!detail.height) { detail.height = body.offsetHeight; card.style.height = `${detail.height}px`; $("path", card).setAttribute("d", cardPath(CARD.width, detail.height / big, detail.height / big / 2 + (size.H / 2 + centre(0) * S - size.H / 2) / big, "right", big)); }
    const k = spring(u - .15, .5, .78), light = (index) => at < 0 ? 1 : index === at ? mix(.3, 1, part(since, 0, .2)) : index === at - 1 ? mix(1, .3, part(since, 0, .2)) : .3;
    style(card, "opacity", (part(u, .15, .12) * (1 - away)).toFixed(3)); style(card, "transform", `translateY(${(size.H / 2 - detail.height / 2).toFixed(2)}px) scale(${mix(.86, 1, k).toFixed(4)})`); style(card, "transform-origin", "108% 25%");
    for (const each of parts) style(each, "opacity", each.dataset.part === undefined ? "1" : (at === 0 && since < .2 && +each.dataset.part ? mix(1, .3, part(since, 0, .2)) : at === 0 && !+each.dataset.part ? 1 : light(+each.dataset.part)).toFixed(3));
    bars.forEach((bar, i) => style(bar, "transform", `scaleY(${(at < 2 ? 1 : at > 2 ? 1 : Math.max(out(part(since, i * .015, .4)), .05)).toFixed(3)})`));
    [...row("detail", ".line")].forEach((line, i) => rise(line, u, .1 + i * .4, 7.65));
    list.forEach((line, i) => { const comes = [1.1, 2.6, 4.1, 5.6][i]; style(line, "opacity", (part(u, comes, .2) * (at > i ? mix(1, .35, part(u, [2.6, 4.1, 5.6, 9][i], .2)) : 1) * (1 - away)).toFixed(3)); style(line, "transform", `translateX(${(-30 * (1 - out(part(u, comes, .4)))).toFixed(2)}px)`); });
  }
  if (show(all.split, name === "split")) {
    [...row("split", ".line")].forEach((line, i) => rise(line, u, i * .4));
    const chosen = TURNS.findLastIndex((at) => u >= at);
    splitTabs.forEach((tab, i) => { style(tab, "opacity", part(u, .5, .2).toFixed(2)); const on = i === chosen ? "on" : ""; if (tab.className !== on) tab.className = on; });
    splits.forEach(({ rows, lines }, i) => { if (!show(rows, i === chosen)) return; const list = spend[SPLITS[i]]; lines.forEach(({ line, bar, used, cost }, k) => { const at = TURNS[i] + k * .07, grown = out(part(u, at, .8)); style(line, "opacity", part(u, at, .15).toFixed(2)); style(line, "transform", `translateY(${(24 * (1 - out(part(u, at, .4)))).toFixed(2)}px)`); style(bar, "transform", `scaleX(${(list[k].used / list[0].used * grown).toFixed(4)})`); text(used, amount(list[k].used)); text(cost, dollars(list[k].cost)); }); });
  }
  if (show(all.trends, name === "trends")) {
    [...row("trends", ".line")].forEach((line, i) => rise(line, u, i * .5)); style($(".crumb", all.trends), "opacity", part(u, .8, .25).toFixed(2));
    trends.forEach(({ box, line }, i) => { const at = 1 + i * .5, k = spring(u - at, .45, .8); style(box, "opacity", part(u, at, .12).toFixed(2)); style(box, "transform", `translateY(${(40 * (1 - k)).toFixed(2)}px)`); style(line, "stroke-dasharray", `${both(part(u, at + .1, 1.3)).toFixed(4)} 2`); });
  }
  if (show(all.table, name === "table")) {
    [...row("table", ".line")].forEach((line, i) => rise(line, u, i * .5));
    tableRows.forEach((line, i) => { const at = 1 + i * .25; style(line, "opacity", part(u, at, .15).toFixed(2)); style(line, "transform", `translateY(${(26 * (1 - out(part(u, at, .4)))).toFixed(2)}px)`); });
  }
  if (show(all.more, name === "more")) {
    rise(row("more", ".line")[0], u, 0);
    moreRows.forEach((line, i) => { const at = .5 + i * .5, k = spring(u - at, .4, .7); style(line, "opacity", part(u, at, .1).toFixed(2)); style(line, "transform", `translateX(${(-50 * (1 - k)).toFixed(2)}px)`); });
  }
  if (show(all.review, name === "review")) {
    [...row("review", ".line")].forEach((line, i) => rise(line, u, [0, .5, 1][i]));
    prints.forEach((print, i) => { const k = spring(u - .5 - i, .6, .78), [x, turn] = LIES[i]; style(print, "opacity", part(u, .5 + i, .08).toFixed(2)); move(print, x + 700 * (1 - k), 0, .96, turn + 14 * (1 - k)); });
  }
}

/**
 * Scenes put in between: [when in the first cut, how long, which]. The first cut stands still meanwhile, so its own times
 * never change. Every length is whole bars of two seconds, which keeps everything after it on the beat.
 */
const INSERTS = [[25.4, 8, "detail"], [25.4, 6, "tints"], [25.4, 6, "pace"], [28.7, 2, "again"], [28.75, 8, "dock"], [39, 4, "pair"], [44, 8, "split"], [44, 6, "trends"], [44, 6, "table"], [44, 6, "review"], [44, 6, "more"]];
function clockOf(time) {
  let late = 0;
  for (const [at, length, name] of INSERTS) { if (time < at + late) break; if (time < at + late + length) return { t: at - .001, name, u: time - at - late }; late += length; }
  return { t: time - late, name: "", u: 0 };
}
const CAPTIONS = { detail: "note_detail", tints: "note", pace: "note_pace", again: "note_alert", dock: "note", pair: "note_review", split: "note_split", trends: "note_tokens", table: "note_split", review: "note_review", more: "note" };

function draw(time) {
  const { t, name, u } = clockOf(time), { W, H } = size, OY = (H - 1080) / 2;
  drawBetween(name, u, OY);
  if (show(all.stop, t < 8)) {
    const back = both(part(t, 5.35, .7)), typed = Math.floor(words.prompt.length * part(t, .4, 1.5));
    const agent = $(".agent", all.stop); move(agent, back * 400, back * 30 + 60 * (1 - out(part(t, 0, .6))), mix(1, .84, back)); style(agent, "opacity", (part(t, 0, .3) * mix(1, .26, back)).toFixed(3));
    text($(".typed", lines), words.prompt.slice(0, typed)); style($(".caret", lines), "opacity", t < 2.1 && (t < 1.95 || t % 1 < .5) ? "1" : "0");
    steps.forEach((step, i) => style(step, "opacity", part(t, [2.25, 2.75, 3.25, 3.75, 5][i], .08).toFixed(2)));
    const bar = $(".bar b", lines); style(bar, "width", `${(62 * Math.min(part(t, 3.85, 1.15), 1)).toFixed(2)}%`); style(bar, "background", t < 5 ? "#c8f03c" : "#77777c");
    $$(".line", all.stop).forEach((line, i) => rise(line, t, [5.5, 6.25][i], 7.65));
  }
  if (show(all.pages, t >= 8 && t < 15.4)) [...row("pages", ".line")].forEach((line, i) => rise(line, t, [8, 8.75][i]));
  if (show(paper, (t >= 14.2 && t < 30) || (t >= 44 && t < 49))) {
    const k = t < 40 ? both(part(t, 14.2, .9)) : 1;
    style(paper, "clip-path", k < 1 ? `circle(${(k * Math.hypot(W, H / 2) * 1.02).toFixed(1)}px at 100% 50%)` : "none");
  }
  if (show(all.flying, t >= 9.5 && t < 15.7)) windows.forEach((element, i) => {
    const pop = spring(t - POPS[i], .4, .68), leave = 14 + (i < 5 ? i * .125 : .1 + (i - 5) * .1), k = into(part(t, leave, .75)), [x, y, turn] = PLACES[i];
    if (!show(element, pop > 0 && k < 1)) return;
    const toX = W - RAIL * S / 2, toY = H / 2 + centre(i < 5 ? i : (i - 5) % 5) * S;
    move(element, mix(x * W, toX, k) - 390, mix(OY + y * 1080, toY, Math.sqrt(k)) - 250, mix(.8 + .2 * pop, .06, Math.sqrt(k)), turn * (1 - k)); style(element, "opacity", Math.min(part(t, POPS[i], .1), 1 - part(k, .8, .2)).toFixed(3));
  });
  if (show(all.meet, t >= 15.3 && t < 20.5)) {
    const image = $("img", all.meet), away = into(part(t, 20, .4)); style(all.meet, "transform", `translate(${-away * 260}px, ${OY}px)`); style(all.meet, "opacity", (1 - away).toFixed(3));
    const pop = spring(t - 15.5, .5, .62); style(image, "transform", `scale(${Math.max(pop, 0).toFixed(4)})`);
    [...row("meet", ".line")].forEach((line, i) => rise(line, t, [15.65, 16.5][i]));
  }
  if (show(all.read, t >= 21 && t < 25.4)) {
    style(all.read, "transform", `translateY(${OY}px)`);
    const chosen = t < 23.1 ? 0 : 1, value = Math.round(track(t, 0, [[21, 62], [23, 11]], .5, .9)), away = into(part(t, 25, .35)), name = $(".name", all.read), figure = $(".left", all.read);
    text(name, accounts[chosen].name); style(name, "opacity", ((t < 23.1 ? part(t, 21, .16) * (1 - part(t, 23, .1)) : part(t, 23.1, .16)) * (1 - away)).toFixed(3));
    text($("span", figure), app["%@ left"].replace("%@", `${value}%`)); style(figure, "opacity", (part(t, 21, .16) * (1 - away)).toFixed(3)); style(figure, "--left", (value / 100).toFixed(3));
  }
  if (show(all.alert, t >= 25.4 && t < 28.75)) {
    [...row("alert", ".line")].forEach((line, i) => rise(line, t, [25.5, 26][i]));
    TOASTS.forEach((toast, i) => { const age = i ? name === "again" ? u - .3 : t > 28.7 || name === "dock" ? 9 : -1 : t - 26.75, k = spring(age, .5, .7); style(toast, "opacity", part(age, 0, .15).toFixed(3)); move(toast, 0, OY + 90 * (1 - k), .94 + .06 * k); });
  }
  if (show(lime, (t >= 28.75 && t < 34) || t >= 56)) style(lime, "clip-path", t < 40 ? `inset(0 0 0 ${(100 * (1 - both(part(t, 28.75, .7)))).toFixed(3)}%)` : "none");
  if (show(all.bots, t >= 28.9 && t < 34)) {
    style(all.bots, "transform", `translateY(${OY}px)`); rise(row("bots", ".line")[0], t, 29.35);
    $$(".seat", seats).forEach((seat, i) => { const k = spring(t - 29.5 - i * .125, .55, .55); style(seat, "transform", `translateY(${(420 * (1 - k)).toFixed(2)}px) scale(${(.6 + .4 * k).toFixed(4)})`); style(seat, "opacity", part(t, 29.5 + i * .125, .1).toFixed(2)); if (t > 29.4) drawRobot(seat.firstChild, i, t, ...lifeOf(i, t, 1.6)); });
  }
  if (show(all.services, t >= 34 && t < 39)) {
    const grid = $(".grid", all.services), dim = both(part(t, 35.75, .5)); style(grid, "transform", `translate(-50%, -50%) scale(${mix(1.06, 1, part(t, 34, 5)).toFixed(4)})`); style(grid, "opacity", mix(1, .16, dim).toFixed(3));
    cells.forEach((cell, i) => { const x = i % 11 - 5, y = Math.floor(i / 11) - 3.5, k = spring(t - 34 - Math.hypot(x, y * 1.5) * .13, .4, .65); style(cell, "transform", `scale(${Math.max(k, 0).toFixed(4)})`); });
    const number = $(".count b", all.services), k = spring(t - 36, .45, .6); style(number, "transform", `translateY(${OY}px) scale(${mix(1.5, 1, k).toFixed(4)})`); style(number, "opacity", part(t, 36, .1).toFixed(2));
    style($(".count", all.services), "margin-top", `${OY}px`); rise(row("services", ".line")[0], t, 36.5);
  }
  if (show(all.tokens, t >= 39 && t < 44)) {
    style(all.tokens, "transform", `translateY(${OY}px)`); [...row("tokens", ".line")].forEach((line, i) => rise(line, t, [39.1, 39.6][i])); drawYear(t);
    const [, before, digits, after] = words.tokens_total.match(/^()([\d.]+)(.*)$/), k = out(part(t, 39.6, 2.6)); text($(".facts b", all.tokens), before + (digits * k).toFixed(digits.split(".")[1]?.length ?? 0) + after); style($(".facts", all.tokens), "opacity", part(t, 39.6, .3).toFixed(3));
  }
  if (show(all.own, t >= 44 && t < 49)) {
    style(all.own, "transform", `translateY(${OY}px)`); [...row("own", ".line")].forEach((line, i) => rise(line, t, 44 + i, Infinity, .45)); style($(".marker", all.own), "transform", `scaleX(${out(part(t, 46.3, .7)).toFixed(4)})`);
  }
  if (show(all.ends, t >= 49 && t < 56)) {
    style(all.ends, "transform", `translateY(${OY}px)`); const [mac, next] = row("ends", ".line"); rise(mac, t, 49.15, 53.4); rise(next, t, 53.9);
    style($(".stars", all.ends), "opacity", (part(t, 51.4, .3) * (1 - part(t, 53.4, .25))).toFixed(3));
  }
  if (show(all.soon, t >= 56)) {
    [...row("soon", ".line")].forEach((line, i) => rise(line, t, [56, 56.5][i], Infinity, .5)); style($("h1", all.soon), "margin-top", `${OY}px`);
    const follow = $(".follow", all.soon), k = out(part(t, 57.5, .6)); style(follow, "opacity", k.toFixed(3)); style(follow, "margin-top", `${(OY + 40 * (1 - k)).toFixed(2)}px`); style($("small", all.soon), "opacity", part(t, 58.5, .5).toFixed(3));
  }
  if (show(taskbar, t >= 58 || document.body.classList.contains("tall"))) {
    style(taskbar, "transform", `translateY(${(76 * (1 - spring(t - 58, .5, .85))).toFixed(2)}px)`);
    const k = spring(t - 59, .5, .5), tray = $("img", taskbar); style(tray, "transform", `translateY(${(-150 * (1 - k)).toFixed(2)}px) scale(${mix(1.8, 1, k).toFixed(4)})`); style(tray, "opacity", part(t, 59, .1).toFixed(2));
  }
  drawPanel(name === "dock" ? 0 : t); drawSky(t);
  if (show(pointer, !name && t >= 20.2 && t < 25.4)) {
    const at = (index) => [W - RAIL * S * .43, middle() + centre(index) * S - 8], a = [W * .56, H * .94], [bx, by] = at(0), [cx, cy] = at(1), one = both(part(t, 20.2, .85)), two = both(part(t, 22.6, .45)), three = both(part(t, 24.9, .8));
    let x = mix(a[0], bx, one), y = mix(a[1], by, one); x = mix(x, cx, two); y = mix(y, cy, two); x = mix(x, W * .64, three); y = mix(y, H * .8, three);
    move(pointer, x, y); style(pointer, "opacity", (part(t, 20.2, .2) * (1 - part(t, 25.05, .3))).toFixed(3));
  }
  // Along the lower edge the panel lies where the small print is.
  const says = name === "dock" && u > 2.95 ? "" : name ? words[CAPTIONS[name]] : t >= 15.8 && t < 25.4 ? words.note : t >= 25.4 && t < 28.75 ? words.note_alert : t >= 29.4 && t < 34 ? words.note_robots : t >= 39.4 && t < 44 ? words.note_tokens : "";
  if (show(caption, !!says)) { text(caption, says); style(caption, "color", name === "review" ? "#3f4d12" : t > 34 ? "#a6a69f" : t > 28.75 ? "#3f4d12" : "#6e6e68"); }
}

// MARK: The player
const LANGUAGE = document.documentElement.lang, start = $("#start"), bar = $("#controls input"), clock = $("#controls time"), PLAY = "M7 4.5v15l12.5-7.5z", PAUSE = "M8 5v14M16 5v14", LOUD = "M4 9.5v5h3.5L12 19V5L7.5 9.5zM15.5 9a4 4 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11", QUIET = "M4 9.5v5h3.5L12 19V5L7.5 9.5zM16 9.5l5 5M21 9.5l-5 5";
/** What is seen before the film is played. */
const POSTER = 19;
const player = { t: 0, playing: false, loud: true };
/** The whole sound, mixed by sound.py. */
const sound = $("#sound");
const icon = (name, d) => $(`[data-do=${name}] path`).setAttribute("d", d);
function fit() {
  const k = Math.min(innerWidth / 1920, innerHeight / 1080); size.W = innerWidth / k; size.H = innerHeight / k; devicePixelRatio = window.devicePixelRatio * k;
  stage.style.width = `${size.W}px`; stage.style.height = `${size.H}px`; stage.style.transform = `scale(${k})`; stage.style.setProperty("--oy", `${(size.H - 1080) / 2}px`); draw(player.t || player.playing ? player.t : POSTER);
}
/** Headings are set as large as their width allows, whatever fonts the machine has. */
function measure() {
  const reserve = { detail: 960, tints: 850, pace: 1580, dock: 1500, pair: 960, split: 1040, trends: 1100, table: 1680, review: 960, more: 1680, stop: 1680, pages: 1680, alert: 1580, bots: 1560, tokens: 1690, own: 1680, soon: 1480 };
  for (const [id, wide] of Object.entries(reserve)) for (const heading of $$("h1", all[id])) { heading.style.fontSize = ""; const widest = Math.max(...$$(".fit", heading).map((line) => line.offsetWidth)); if (widest > wide) heading.style.fontSize = `${parseFloat(getComputedStyle(heading).fontSize) * wide / widest}px`; }
}
const mmss = (t) => `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, "0")}`;
function silence() { sound.pause(); }
function listen() { if (!player.loud) return; sound.currentTime = player.t; sound.play().catch(() => {}); }
function shown() { icon("play", player.playing ? PAUSE : PLAY); icon("mute", player.loud ? LOUD : QUIET); start.hidden = player.playing || (player.t > 0 && player.t < LENGTH); $("span", start).textContent = player.t >= LENGTH ? words.replay : words.play; start.classList.toggle("ended", player.t >= LENGTH); }
function seek(t) { player.t = clamp(t, 0, LENGTH); silence(); if (player.playing && player.t < LENGTH) listen(); draw(player.t); tell(); shown(); }
function play(on = !player.playing) { if (on && player.t >= LENGTH) player.t = 0; player.playing = on; on ? listen() : silence(); player.last = performance.now(); if (on) requestAnimationFrame(tick); shown(); }
function tell() { bar.value = player.t; clock.textContent = `${mmss(player.t)} / ${mmss(LENGTH)}`; }
function tick(now) {
  if (!player.playing) return;
  player.t = Math.min(player.t + Math.max(now - player.last, 0) / 1000, LENGTH); player.last = now;
  // The picture follows the sound: a little at a time, or at once if they are far apart.
  if (!sound.paused && !sound.seeking && sound.currentTime > 0 && !sound.ended) { const off = sound.currentTime - player.t; player.t = clamp(player.t + (Math.abs(off) > .25 ? off : off * .1), 0, LENGTH); }
  draw(player.t); tell();
  if (player.t >= LENGTH) { player.playing = false; shown(); wake(); } else requestAnimationFrame(tick);
}
let sleeping; const wake = () => { document.body.classList.add("awake"); document.body.classList.remove("asleep"); clearTimeout(sleeping); sleeping = setTimeout(() => { if (player.playing) { document.body.classList.remove("awake"); document.body.classList.add("asleep"); } }, 1800); };
const full = () => document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen?.();
const mute = () => { player.loud = !player.loud; player.loud ? player.playing && listen() : silence(); shown(); };
const ACTIONS = { play: () => play(), mute, full };
start.addEventListener("click", (event) => { event.stopPropagation(); play(true); }); stage.addEventListener("click", () => play());
for (const button of $$("#controls button")) button.addEventListener("click", () => { ACTIONS[button.dataset.do](); button.blur(); });
bar.max = LENGTH; bar.addEventListener("input", () => seek(+bar.value)); bar.addEventListener("change", () => bar.blur());
addEventListener("pointermove", wake); addEventListener("resize", fit);
document.addEventListener("visibilitychange", () => { if (document.hidden && player.playing) play(false); });
addEventListener("keydown", (event) => { if (event.metaKey || event.ctrlKey || event.altKey) return; const act = { " ": () => play(), ArrowRight: () => seek(player.t + 5), ArrowLeft: () => seek(player.t - 5), r: () => { player.playing = false; player.t = 0; play(true); }, m: mute, f: full }[event.key]; if (!act || (event.key === " " && event.target.tagName === "BUTTON")) return; event.preventDefault(); act(); wake(); });

for (const svg of ["rail", "card"]) $(`.${svg} path`, panel).setAttribute("fill", "#000");
measure(); fit();
// What takes a moment the first time is made before the film starts, not in the middle of it.
for (const t of [12.6, 14.6, 21.2, 27, 34, 42, 47, 52.5, 54, 56.6, 63, 66, 72, 27, 80, 84, 88, 94.2, 98.5, 102, 108, 124, POSTER]) draw(t);
tell(); shown(); wake();
/** For render.mjs: a frame at a time. */
globalThis.film = { LENGTH, lang: LANGUAGE, still(t) { document.body.classList.add("bare"); player.t = t; draw(t); } };
})();
