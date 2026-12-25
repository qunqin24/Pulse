// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
//
// What the page does with the panel. In a wide window there is one panel, fixed
// to the window's edge, and each section says how it stands (`data-panel`). In a
// narrow one it stays under the heading, and the sections that need a panel have
// one of their own in a `.stage`.

import { Panel, ringMarkup, shown as count, wait } from "./panel.js";
import { Robot } from "./robots.js";

const page = JSON.parse(document.getElementById("page").textContent);
const narrow = matchMedia("(max-width: 999px)");
const still = matchMedia("(prefers-reduced-motion: reduce)");
const $ = (id) => document.getElementById(id);

// The limits reset at real times from now, written the way the reader's language does.
const now = new Date();
const date = (hours) => {
  const at = new Date(now.getTime() + hours * 3600e3);
  at.setMinutes(Math.round(at.getMinutes() / 5) * 5);
  const day = at.toDateString() === now.toDateString() ? {} : { month: "short", day: "numeric" };
  return new Intl.DateTimeFormat(page.lang, { ...day, hour: "numeric", minute: "2-digit" }).format(at);
};
const words = page.text;
const put = (pattern, ...values) => values.reduce((text, value) => text.replace("%@", value), pattern);
const dollars = (amount) => new Intl.NumberFormat(page.lang, {
  style: "currency", currency: "USD", currencyDisplay: "narrowSymbol", minimumFractionDigits: amount < 100 && amount % 1 ? 2 : 0, maximumFractionDigits: amount < 100 ? 2 : 0,
}).format(amount);
/** Millions of tokens in the units the app uses: K, M and B in Russian too. */
const tokens = (millions) => new Intl.NumberFormat(page.lang === "ru" ? "en" : page.lang, { notation: "compact", maximumFractionDigits: 1 }).format(millions * 1e6);

/** An agent's last 31 days, made up from its name: the same on every visit, quieter at weekends. */
function days({ name, tokens: usual }) {
  let seed = [...name].reduce((sum, letter) => (sum * 33 + letter.codePointAt(0)) % 9973, 5);
  return Array.from({ length: 31 }, (_, index) => {
    seed = (seed * 7919 + 104729) % 99991;
    const day = new Date(now.getTime() - (30 - index) * 864e5).getDay();
    return usual * (.35 + 1.3 * seed / 99991) * (day % 6 ? 1 : .22);
  });
}
const agents = page.spend.agents.map((agent) => ({ ...agent, days: days(agent) }));
const sum = (values) => values.reduce((total, value) => total + value, 0);

/** The pace so far carried on, as BurnRate does: whether the limit is gone before it resets. */
function forecast({ used, hours, window }) {
  const lasts = (100 - used) / (used / (window - hours));
  if (lasts >= hours) return { text: words.lasts, short: false };
  const rounded = Math.round(lasts * 2) / 2;
  return { text: put(words.runsOut, put(words.hours, new Intl.NumberFormat(page.lang).format(rounded))), short: true };
}

const accounts = page.accounts.map((account) => {
  const agent = agents.find((each) => each.name === account.agent);
  return {
    ...account,
    limits: account.limits.map((limit) => ({
      ...limit, reset: date(limit.hours), elapsed: 100 * (1 - limit.hours / limit.window), forecast: forecast(limit),
      value: limit.worth && put(words.value, dollars(limit.worth), dollars(limit.worth * limit.used / 100)),
    })),
    history: agent && {
      spans: [[words.today, 1], [words.week, 7], [words.month, 31]].map(([title, length]) => {
        const total = sum(agent.days.slice(-length));
        return [title, tokens(total), dollars(total * agent.rate)];
      }),
      days: agent.days.map((day) => day / Math.max(...agent.days)),
      rows: [[words.model, agent.model], [words.cache, `${agent.cache}%`]],
    },
  };
});

// MARK: The reading beside the panel

const number = $("reading-number"), figure = $("reading-figure"), name = $("reading-name");
let shown = 100 - accounts[0].limits[0].used, reading = 0;
function read(account) {
  const from = shown, to = 100 - account.limits[0].used, began = performance.now();
  cancelAnimationFrame(reading);
  const draw = (value) => {
    shown = value;
    number.textContent = Math.round(value);
    figure.style.setProperty("--left", (value / 100).toFixed(4));
  };
  const tick = (time) => {
    const t = Math.min(Math.max(time - began, 0) / 480, 1);
    draw(from + (to - from) * (1 - (1 - t) ** 3));
    if (t < 1) reading = requestAnimationFrame(tick);
  };
  name.classList.add("changing");
  setTimeout(() => { name.textContent = account.name; name.classList.remove("changing"); }, still.matches ? 0 : 110);
  if (still.matches) draw(to); else reading = requestAnimationFrame(tick);
}

// MARK: Panels

const main = new Panel($("panel"), {
  accounts, text: page.text, dock: narrow.matches ? "bottom" : "right", pinned: true,
  onSelect(account) {
    read(account);
    lensAccount = account;
    drawLens();
    if (account.robot?.figure) wear(account.robot.figure, account.robot.color);
  },
});
const stages = {};

function layOut() {
  if (narrow.matches) {
    if (main.dock !== "bottom") Object.assign(main, { dock: "bottom", folds: false, pinned: true, frame: document.body });
    main.frame = $("hero-frame");
    main.root.dataset.surface = "black";
    main.setOpen(true);
    main.showCard(true);
    // A stage's height follows the page's scale, so that comes first.
    main.layOut();
    document.documentElement.style.setProperty("--s", main.scale.toFixed(3));
    for (const frame of document.querySelectorAll(".stage")) {
      const { stage, edge: dock, surface, pinned } = frame.dataset;
      const fresh = !stages[stage];
      stages[stage] ??= Object.assign(
        new Panel(frame.querySelector(".panel"), { accounts: main.accounts, text: page.text, frame, dock, surface, pinned: pinned !== undefined }),
        { waiting: true },
      );
      if (fresh) {
        const { select, ...look } = JSON.parse(frame.closest("[data-panel]").dataset.panel);
        stages[stage].setLook(look);
        if (select) stages[stage].select(accounts.findIndex((account) => account.name === select));
      }
      stages[stage].layOut();
    }
  } else {
    main.frame = null;
    if (current) main.set(state(current)); else main.dock = "right";
  }
  main.layOut();
  document.documentElement.style.setProperty("--s", main.scale.toFixed(3));
  slide();
}

/** The panel a section's controls work on. */
const panelIn = (section) => narrow.matches ? stages[section.querySelector(".stage")?.dataset.stage] : main;

// MARK: Sections

const sections = [...document.querySelectorAll("[data-panel]")];
const chosen = new Map();
const state = (section) => ({
  dock: "right", surface: "black", folds: false, pinned: false, clock: false, second: false, busy: false, remaining: true,
  robots: false, mood: "idle", material: "flat", forecast: false, value: false, history: false, cardless: false, ...JSON.parse(section.dataset.panel), ...chosen.get(section),
});
let current = null;

function follow() {
  slide();
  const middle = innerHeight / 2;
  const section = sections.find((each) => each.getBoundingClientRect().bottom > middle) ?? sections.at(-1);
  if (section === current) return;
  const first = !current;
  current = section;
  if (!narrow.matches && !(first && section === sections[0])) main.set(state(section));
}

// Panels in stages open when they are reached.
const reached = new IntersectionObserver((entries) => {
  for (const { target, isIntersecting } of entries) {
    const panel = stages[target.dataset.stage];
    if (isIntersecting && panel?.waiting) { panel.waiting = false; panel.start(); }
  }
}, { threshold: .4 });
document.querySelectorAll(".stage").forEach((stage) => reached.observe(stage));

/** Buttons that each set one thing on the panel: `data-set='{"dock":"left"}'`. */
for (const group of document.querySelectorAll(".choices")) {
  const section = group.closest("[data-panel]");
  group.addEventListener("click", (event) => {
    const button = event.target.closest("button");
    if (!button) return;
    const change = JSON.parse(button.dataset.set);
    if ("toggle" in button.dataset) {
      const on = button.getAttribute("aria-pressed") !== "true";
      button.setAttribute("aria-pressed", on);
      for (const key in change) change[key] = on;
    } else {
      group.querySelectorAll("button:not([data-toggle])").forEach((each) => each.setAttribute("aria-pressed", each === button));
    }
    section.dispatchEvent(new CustomEvent("choice", { detail: change }));
    chosen.set(section, { ...chosen.get(section), ...change });
    panelIn(section)?.set(change);
  });
}

// MARK: One ring, close up

const lens = $("lens");
let lensAccount = accounts[0];
function drawLens() {
  const look = { ...JSON.parse($("rings").dataset.panel), remaining: true, ...chosen.get($("rings")) };
  lens.innerHTML = `${ringMarkup(lensAccount, look)}<p><span>${lensAccount.name}</span> <b>${count(lensAccount.limits[0].used, look.remaining)}%</b></p>`;
}
$("rings").addEventListener("choice", () => setTimeout(drawLens));
drawLens();

// MARK: Robots

const figures = [...document.querySelectorAll("#figures button")];
const robot = new Robot($("robot"), { ...accounts[0].robot, room: 1.6, material: "fluffy" });
for (const button of figures) new Robot(button.firstElementChild, { figure: button.dataset.figure, color: "#8f8f8a", moves: false });
function wear(figure, color) {
  Object.assign(robot, { figure, color });
  figures.forEach((button) => button.setAttribute("aria-pressed", button.dataset.figure === figure));
}
$("figures").addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button) return;
  const { robot: worn } = main.accounts[main.selected];
  if (worn) worn.figure = button.dataset.figure;
  if (main.robots[main.selected]) main.robots[main.selected].figure = button.dataset.figure;
  wear(button.dataset.figure, robot.color);
});
$("robots").addEventListener("choice", ({ detail }) => { Object.assign(robot, detail); });
wear(robot.figure, robot.color);

// MARK: Menu bar

const menuTabs = $("menu-tabs"), menuBody = $("menu-body"), usage = $("menubar-usage");
const symbol = (icon) => `<svg aria-hidden="true"><use href="#${icon}"/></svg>`;
const level = (used) => used < 50 ? "good" : used < 75 ? "caution" : "warning";
let menuStyle = "figure", menuTab = 0;
function drawMenu() {
  // The menu bar speaks for the account chosen in Settings, whichever tab is open.
  const [{ icon, limits }] = accounts, [first] = limits, left = 100 - first.used;
  const short = (limit) => ({ 5: `5h/${100 - limit.used}%`, 168: `${words.short}/${100 - limit.used}%` })[limit.window] ?? `${100 - limit.used}%`;
  usage.className = level(first.used);
  usage.innerHTML = symbol(icon) + {
    figure: `<span>${left}%</span>`,
    ring: `<svg class="tiny" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6"/><circle class="arc" cx="8" cy="8" r="6" pathLength="100" stroke-dasharray="${left} 200" transform="rotate(-90 8 8)"/></svg>`,
    split: `<span>${[...limits].sort((a, b) => a.window - b.window).map(short).join("&ensp;")}</span>`,
  }[menuStyle];
  [...menuTabs.children].forEach((tab, index) => tab.setAttribute("aria-pressed", index === menuTab));
  const open = accounts[menuTab - 1];
  menuBody.innerHTML = open
    ? `<div class="menu-head"><b>${open.name}</b><span>${open.plan ?? ""}</span><small>${words.updated}</small></div>`
      + open.limits.map((limit) => `<div class="menu-limit ${level(limit.used)}"><p><b>${limit.title}</b><span>${put(words.resets, limit.reset)}</span></p>
        <div class="meter"><i style="width:${100 - limit.used}%"></i></div><small>${put(words.leftFirst, `${100 - limit.used}%`)}</small></div>`).join("")
    : accounts.map(({ icon, name, limits: [limit] }) => `<button type="button" class="menu-row ${level(limit.used)}">${symbol(icon)}<b>${name}</b><strong>${100 - limit.used}%</strong><span>${limit.title} · ${put(words.resets, limit.reset)}</span></button>`).join("");
  $("menu-page").hidden = !open;
  $("menu-page").innerHTML = open ? `${symbol("compass")}<span>${put(words.usagePage, open.name)}</span>` : "";
}
menuTabs.innerHTML = [`<button type="button">${symbol("overview")}<span>${words.overview}</span></button>`,
  ...accounts.map(({ icon, name }) => `<button type="button" title="${name}">${symbol(icon)}<span>${name}</span></button>`)].join("");
/** A name a little too wide for its tab is set smaller, down to seven tenths, before it is cut. */
new ResizeObserver(() => {
  for (const name of menuTabs.querySelectorAll("span")) {
    name.style.fontSize = "";
    const wide = name.scrollWidth / name.clientWidth;
    if (wide > 1) name.style.fontSize = `${Math.max(.68, .93 / wide)}em`;
  }
}).observe(menuTabs);
menuTabs.addEventListener("click", (event) => {
  const tab = event.target.closest("button");
  if (tab) { menuTab = [...menuTabs.children].indexOf(tab); drawMenu(); }
});
menuBody.addEventListener("click", (event) => {
  const row = event.target.closest("button");
  if (row) { menuTab = [...menuBody.children].indexOf(row) + 1; drawMenu(); }
});
$("menubar").addEventListener("choice", ({ detail }) => { menuStyle = detail.menu; drawMenu(); });
drawMenu();

// MARK: Token spend

let span = 31, by = "agent";
const bars = $("spend-days"), said = $("spend-said");
const dayName = (index) => new Intl.DateTimeFormat(page.lang, { month: "short", day: "numeric" }).format(new Date(now.getTime() - (30 - index) * 864e5));
function drawSpend() {
  const from = 31 - span;
  const spent = (list) => list.map((agent) => sum(agent.days.slice(from)) * agent.rate);
  const total = sum(spent(agents)), used = sum(agents.map((agent) => sum(agent.days.slice(from))));
  $("spend-total").textContent = dollars(total);
  const say = said.textContent = put(words.tokens, tokens(used));
  const daily = Array.from({ length: span }, (_, index) => ({
    index: from + index, cost: sum(agents.map((agent) => agent.days[from + index] * agent.rate)), used: sum(agents.map((agent) => agent.days[from + index])),
  }));
  const top = Math.max(...daily.map((day) => day.cost));
  bars.innerHTML = daily.map((day) => `<i style="height:${(day.cost / top * 100).toFixed(1)}%"></i>`).join("");
  $("spend-from").textContent = dayName(from);
  $("spend-to").textContent = words.today;
  const point = (event) => {
    const box = bars.getBoundingClientRect(), index = Math.floor((event.clientX - box.left) / box.width * span);
    const day = daily[Math.min(Math.max(index, 0), span - 1)];
    [...bars.children].forEach((bar, each) => bar.classList.toggle("on", daily[each] === day));
    said.textContent = `${dayName(day.index)} · ${dollars(day.cost)} · ${put(words.tokens, tokens(day.used))}`;
  };
  bars.onpointermove = bars.onpointerdown = point;
  bars.onpointerleave = () => { said.textContent = say; bars.querySelector(".on")?.classList.remove("on"); };

  const rows = new Map();
  if (by === "agent") agents.forEach((agent, index) => rows.set(agent.name, { icon: agent.icon, cost: spent(agents)[index] }));
  else for (const { name, agent: owner, share } of page.spend.models) {
    const agent = agents.find((each) => each.name === owner);
    rows.set(name, { cost: (rows.get(name)?.cost ?? 0) + share * sum(agent.days.slice(from)) * agent.rate });
  }
  const sorted = [...rows].sort((a, b) => b[1].cost - a[1].cost);
  $("spend-rows").innerHTML = sorted.map(([name, { icon, cost }]) =>
    `<li><span>${icon ? symbol(icon) : ""}${name}</span><i><i style="width:${(cost / sorted[0][1].cost * 100).toFixed(1)}%"></i></i><b>${dollars(cost)}</b></li>`).join("");
}
$("spend").addEventListener("choice", ({ detail }) => { span = detail.span ?? span; by = detail.by ?? by; drawSpend(); });
drawSpend();

// MARK: Window starter, developers

$("starter").addEventListener("choice", ({ detail }) => { $("timeline").classList.toggle("on", detail.starter); });
$("developers").addEventListener("choice", ({ detail }) => {
  document.querySelectorAll("#developers pre").forEach((sample) => { sample.hidden = sample.dataset.sample !== detail.sample; });
});

// MARK: Services

const list = $("services-list"), none = $("services-none"), most = 6;
const services = [...list.querySelectorAll("button")];
const onRail = () => new Set(main.accounts.map((account) => account.name));
function markServices() {
  const names = onRail();
  services.forEach((button) => button.setAttribute("aria-pressed", names.has(button.dataset.name)));
}
list.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button) return;
  const { name, icon } = button.dataset;
  let next = main.accounts.filter((account) => account.name !== name);
  if (next.length === main.accounts.length) {
    // An example like the rest: a figure from the name, so it is the same each time.
    const used = [...name].reduce((sum, letter) => (sum * 31 + letter.codePointAt(0)) % 83, 7) + 4;
    const known = accounts.find((account) => account.name === name);
    next.push(known ?? { icon, name, robot: {}, limits: [{ title: page.example, used, reset: "" }] });
    if (next.length > most) next.splice(0, next.length - most);
  }
  if (!next.length) return;
  for (const panel of [main, stages.services]) {
    if (!panel) continue;
    panel.setAccounts(next);
    panel.layOut();
    panel.fillArcs();
  }
  drawLens();
  markServices();
});
$("services-search").addEventListener("input", (event) => {
  const query = event.target.value.trim().toLowerCase();
  let found = 0;
  for (const button of services) {
    const matches = button.dataset.name.toLowerCase().includes(query);
    button.parentElement.hidden = !matches;
    found += matches;
  }
  none.hidden = found > 0;
});
markServices();

// MARK: Recap cards, moved sideways by scrolling down

const recap = $("recap"), strip = $("recap-strip");
function slide() {
  if (narrow.matches || still.matches) { strip.style.transform = ""; recap.style.height = ""; return; }
  const travel = Math.max(strip.scrollWidth - document.documentElement.clientWidth, 0);
  const height = `${innerHeight + travel}px`;
  if (recap.style.height !== height) recap.style.height = height;
  const along = Math.min(Math.max(-recap.getBoundingClientRect().top, 0), travel);
  strip.style.transform = `translateX(${-along}px)`;
}

// MARK: Languages

const map = $("map"), { world } = page;
/** Land as dots, brighter around each flag. No borders: a flag marks where a language is spoken. */
function drawMap() {
  const width = map.clientWidth, ratio = Math.min(devicePixelRatio, 2), cell = width / ((world.east - world.west) / world.step);
  if (!width) return;
  map.width = Math.round(width * ratio);
  map.height = Math.round(map.clientHeight * ratio);
  // Dots of a pixel or so need more light to be seen.
  const pen = map.getContext("2d"), dim = cell < 3 ? .5 : .26;
  pen.scale(ratio, ratio);
  world.rows.forEach((runs, row) => {
    for (let run = 0; run < runs.length; run += 2) {
      for (let column = runs[run]; column < runs[run] + runs[run + 1]; column++) {
        const across = column + row % 2 / 2, east = world.west + across * world.step, north = world.north - row * world.step;
        const near = Math.max(0, ...world.lit.map(([x, y, reach]) => 1 - Math.hypot((east - x) * Math.cos(y * Math.PI / 180), north - y) / reach));
        pen.fillStyle = near ? `rgb(200 240 60 / ${dim + (1 - dim) * near})` : `rgb(255 255 255 / ${dim})`;
        pen.beginPath();
        pen.arc((across + .5) * cell, (row + .5) * 1.2 * cell, cell * (cell < 3 ? .42 : .34), 0, 7);
        pen.fill();
      }
    }
  });
}
document.querySelectorAll("#flags li").forEach((flag, index) => {
  flag.style.setProperty("--turn", index);
  const { lang } = flag.firstElementChild;
  // The app writes K, M and B in Russian too.
  flag.querySelector("span").textContent = new Intl.NumberFormat(lang === "ru" ? "en" : lang, { notation: "compact", maximumFractionDigits: 2 }).format(128e6);
});
if (!still.matches) {
  $("world").classList.add("waiting");
  new IntersectionObserver(([{ isIntersecting }], watch) => {
    if (!isIntersecting) return;
    $("world").classList.remove("waiting");
    watch.disconnect();
  }, { threshold: .3 }).observe(map);
}
new ResizeObserver(drawMap).observe(map);

// MARK: Whole screens

// In a wide window a section is a screen, and a wheel stops anywhere between two.
// CSS snapping sends one notch of a wheel back where it came from, so this goes
// on the way the reader was scrolling instead.
/** Where the page may rest: from the top of each section to the end of it, if it is taller than the window
    by more than its own margins can spare. */
function rests() {
  const end = document.documentElement.scrollHeight - innerHeight;
  return [...document.querySelectorAll("main > section, body > footer")].map((part) => {
    const { top, bottom } = part.getBoundingClientRect(), from = Math.min(Math.round(top + scrollY), end);
    const over = bottom - top - innerHeight;
    return [from, Math.min(over > innerHeight * .08 ? Math.round(from + over) : from, end)];
  });
}
/** The scroll position to go to from `at`, having started at `began`; null to stay. */
function settled(at, began, stops) {
  const next = stops.findIndex(([from]) => from > at);
  if (next < 1 || at <= stops[next - 1][1]) return null;
  const before = stops[next - 1][1], after = stops[next][0], moved = at - began;
  // From one of these two the reader's direction decides, past a slip of the finger; from further away, the nearer.
  const near = began >= stops[next - 1][0] && began <= stops[next][1];
  if (near && Math.abs(moved) > 24) return moved > 0 ? after : before;
  return at - before < after - at ? before : after;
}
// A wheel's event can come after the scrolling it did, so the start is where the page last stood.
let stood = scrollY, reader = false, resting;
/** Only what the reader scrolls is settled, not a link or a search in the page. */
const scrolls = (event) => {
  if (narrow.matches || still.matches || event.ctrlKey || event.metaKey) return;
  if (event.type === "keydown" && (!["ArrowDown", "ArrowUp", "PageDown", "PageUp", " "].includes(event.key) || event.target.closest("input, button, a, summary, dialog"))) return;
  reader = true;
  rest();
};
function rest() {
  clearTimeout(resting);
  resting = setTimeout(() => {
    const to = reader && scrollY !== stood ? settled(scrollY, stood, rests()) : null;
    reader = false;
    stood = scrollY;
    if (to !== null && Math.abs(to - scrollY) > 1) scrollTo({ top: to, behavior: "smooth" });
  }, 140);
}
addEventListener("wheel", scrolls, { passive: true });
addEventListener("keydown", scrolls);
addEventListener("scroll", rest, { passive: true });

// MARK: Small things

$("download").addEventListener("click", () => {
  // After the click has started the download, which a dialog does not stop.
  setTimeout(() => $("install").showModal(), 0);
});
const languages = $("languages");
document.addEventListener("click", (event) => { if (!languages.contains(event.target)) languages.open = false; });
languages.addEventListener("keydown", (event) => { if (event.key === "Escape") { languages.open = false; languages.firstElementChild.focus(); } });

// MARK: Opening

layOut();
addEventListener("resize", layOut);
addEventListener("scroll", follow, { passive: true });
narrow.addEventListener("change", layOut);
(async () => {
  await wait(350);
  await main.start();
  follow();
  // Each ring is shown once, unless somebody has pointed at one or moved on.
  if (still.matches) return;
  for (const index of [1, 2, 3, 4, 0]) {
    await wait(2400);
    if (main.touched || scrollY > innerHeight / 3) return;
    main.select(index);
  }
})();
