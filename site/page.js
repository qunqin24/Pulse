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

const YEAR = 365;
/** A day at noon, so that a change of clocks does not move it. */
const dateAgo = (count) => new Date(now.getFullYear(), now.getMonth(), now.getDate() - count, 12);

/** An agent's last 365 days, today's last, made up from its name: the same on every visit, growing over the
    year, quieter at weekends and with days off, which every agent shares. */
function days({ name, tokens: usual }) {
  let seed = [...name].reduce((sum, letter) => (sum * 33 + letter.codePointAt(0)) % 9973, 5);
  return Array.from({ length: YEAR }, (_, index) => {
    seed = (seed * 7919 + 104729) % 99991;
    const ago = YEAR - 1 - index, weekend = !(dateAgo(ago).getDay() % 6);
    if (weekend && ago * 37 % 11 < 4 || ago > 131 && ago < 141 || ago > 297 && ago < 303) return 0;
    return usual * (.35 + 1.3 * seed / 99991) * (weekend ? .22 : 1) * (.55 + .45 * index / YEAR);
  });
}
const agents = page.spend.agents.map((agent) => {
  const year = days(agent);
  return { ...agent, year, days: year.slice(-31) };
});
const sum = (values) => values.reduce((total, value) => total + value, 0);

/** The pace so far carried on, as BurnRate does: whether the limit is gone before it resets. */
function forecast({ used, hours, window }) {
  const lasts = (100 - used) / (used / (window - hours));
  if (lasts >= hours) return { text: words.lasts, short: false };
  const rounded = Math.round(lasts * 2) / 2;
  return { text: put(words.runsOut, put(words.hours, new Intl.NumberFormat(page.lang).format(rounded))), short: true };
}

/** A length of time as DateComponentsFormatter's short style writes it. */
const minutes = (count) => new Intl.NumberFormat(page.lang, { style: "unit", unit: count < 60 ? "minute" : "hour", unitDisplay: "short" }).format(count < 60 ? count : count / 60);
/** With the year, as the app gives it: a credit can last past New Year. */
const expiry = (hours) => new Intl.DateTimeFormat(page.lang, { year: "numeric", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }).format(new Date(now.getFullYear(), now.getMonth(), now.getDate() + Math.round(hours / 24), 9, 30));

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
    credits: account.credits && [[words.credits, put(words.available, account.credits.count)], [words.expiry, expiry(account.credits.hours)]],
    cache: account.cache && [put(words.promptCache, minutes(account.cache[0])), put(words.timeLeft, minutes(account.cache[1]))],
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
    if (!narrow.matches) offerParts(account);
    lensAccount = account;
    offerLooks(false);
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
        new Panel(frame.querySelector(".panel"), { accounts: main.accounts, text: page.text, frame, dock, surface, pinned: pinned !== undefined, onSelect: stage === "details" ? offerParts : undefined }),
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
  robots: false, mood: "idle", material: "flat", forecast: false, value: false, history: false, credits: false, cache: false, share: false, cardless: false, ...JSON.parse(section.dataset.panel), ...chosen.get(section),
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
  if (!narrow.matches) offerParts(main.accounts[main.selected]);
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

/** The card's parts the account can show, as `CardPart.available` has it; the others cannot be chosen. */
function offerParts(account) {
  const has = { forecast: account.limits[0].forecast, value: account.limits[0].value, history: account.history, credits: account.credits, cache: account.cache, share: account.share };
  document.querySelectorAll("#details [data-toggle]").forEach((button) => { button.disabled = !has[Object.keys(JSON.parse(button.dataset.set))[0]]; });
}

// MARK: One ring, close up

const lens = $("lens");
// An account that reports money alone: $20 at the last top-up, so 37% of it is gone.
const prepaid = { icon: "deepseek", name: "DeepSeek", limits: [{ title: `${words.balance} ${dollars(12.6)} · ${words.sinceTopUp}`, used: 37 }] };
let lensAccount = accounts[0];
/** Money has no window, no second limit and no agent, so those three wait while its ring is shown. */
function offerLooks(balance) {
  document.querySelectorAll("#rings [data-toggle]").forEach((button) => {
    const [key] = Object.keys(JSON.parse(button.dataset.set));
    if (key === "balance") button.setAttribute("aria-pressed", balance); else button.disabled = balance && key !== "remaining";
  });
}
function drawLens() {
  const look = { ...JSON.parse($("rings").dataset.panel), remaining: true, ...chosen.get($("rings")) };
  if (lensAccount === prepaid) Object.assign(look, { clock: false, second: false, busy: false });
  lens.innerHTML = `${ringMarkup(lensAccount, look)}<p><span>${lensAccount.name}</span> <b>${count(lensAccount.limits[0].used, look.remaining)}%</b><small>${lensAccount.limits[0].title}</small></p>`;
}
$("rings").addEventListener("choice", ({ detail }) => {
  if (detail.balance !== undefined) {
    lensAccount = detail.balance ? prepaid : main.accounts[main.selected];
    offerLooks(detail.balance);
  }
  setTimeout(drawLens);
});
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

// One choice for both sections: every agent, or the one whose row was chosen.
let span = 30, by = "agent", focus = null, yearView = "daily";
const pool = () => focus ? [focus] : agents;
const shortDay = (ago) => new Intl.DateTimeFormat(page.lang, { month: "short", day: "numeric" }).format(dateAgo(ago));
const facts = (list) => list.filter(Boolean).map(([title, text]) => `<div><dt>${title}</dt><dd>${text}</dd></div>`).join("");
/** Each of the last `length` days: how long ago, tokens in millions and money. */
const dailyOf = (list, length) => Array.from({ length }, (_, index) => {
  const at = YEAR - length + index;
  return { ago: length - 1 - index, used: sum(list.map((agent) => agent.year[at])), cost: sum(list.map((agent) => agent.year[at] * agent.rate)) };
});
/** Reads out what the pointer is on, and puts `rest` back when it leaves. */
function readOut(chart, said, rest, find) {
  const leave = () => { said.textContent = rest; chart.querySelectorAll(".on").forEach((each) => each.classList.remove("on")); };
  chart.onpointermove = chart.onpointerdown = (event) => {
    leave();
    const found = find(event);
    if (found) { found.mark?.classList.add("on"); said.textContent = found.text; }
  };
  chart.onpointerleave = leave;
  leave();
}

/** The rows of a split: icon, name, what stands under it, money and, for a session, no bar. */
function splitRows() {
  const used = (agent) => sum(agent.year.slice(-span)), list = pool();
  const owned = (each) => list.find((agent) => agent.name === each.agent);
  if (by === "session") return page.spend.sessions.filter(owned).slice(0, 5).map((session) => {
    const agent = owned(session), at = new Date(now.getTime() - session.hours * 3600e3);
    return { icon: agent.icon, name: session.title, under: `${new Intl.DateTimeFormat(page.lang, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }).format(at)} · ${session.project}`, cost: session.tokens * agent.rate };
  });
  const rows = new Map();
  if (by === "agent") for (const agent of list) rows.set(agent.name, { name: agent.name, icon: agent.icon, agent, cost: used(agent) * agent.rate, under: put(words.tokens, tokens(used(agent))) });
  else for (const each of page.spend[by === "model" ? "models" : "projects"]) {
    const agent = owned(each);
    if (!agent) continue;
    const row = rows.get(each.name) ?? { name: each.name, icon: each.icon, cost: 0, sessions: 0, last: 99, owners: [] };
    row.cost += each.share * used(agent) * agent.rate;
    row.owners.push(agent.name);
    row.sessions += Math.max(Math.round((each.sessions ?? 0) * span / 30), 1);
    row.last = Math.min(row.last, each.last ?? 0);
    row.under = by === "model" ? row.owners.join(" · ") : put(words.sessions, row.sessions, shortDay(row.last));
    rows.set(each.name, row);
  }
  return [...rows.values()].sort((a, b) => b.cost - a.cost).slice(0, 5);
}

function drawSpend() {
  const list = pool(), daily = dailyOf(list, span), total = sum(daily.map((day) => day.cost)), used = sum(daily.map((day) => day.used));
  $("spend-total").textContent = dollars(total);
  const bars = $("spend-days"), top = Math.max(...daily.map((day) => day.used));
  bars.classList.toggle("many", span > 31);
  bars.innerHTML = daily.map((day) => `<i style="height:${(day.used / top * 100).toFixed(1)}%"></i>`).join("");
  readOut(bars, $("spend-said"), put(words.tokens, tokens(used)), (event) => {
    const box = bars.getBoundingClientRect(), index = Math.min(Math.max(Math.floor((event.clientX - box.left) / box.width * span), 0), span - 1), day = daily[index];
    return { mark: bars.children[index], text: `${shortDay(day.ago)} · ${dollars(day.cost)} · ${put(words.tokens, tokens(day.used))}` };
  });
  $("spend-from").textContent = shortDay(span - 1);
  $("spend-to").textContent = words.today;
  const busiest = daily.reduce((best, day) => day.used > best.used ? day : best);
  $("spend-facts").innerHTML = facts([
    [words.activeDays, put(words.of, daily.filter((day) => day.used).length, span)],
    [words.busiest, `${shortDay(busiest.ago)} · ${tokens(busiest.used)}`],
    !focus && [words.agents, agents.length],
  ]);

  const rows = splitRows(), most = Math.max(...rows.map((row) => row.cost));
  $("spend-rows").innerHTML = rows.map(({ name, icon, under, cost, agent }) => {
    const inside = `${icon ? symbol(icon) : ""}<span><b>${name}</b><small>${under}</small></span><i><i style="width:${(cost / most * 100).toFixed(1)}%"></i></i><strong>${dollars(cost)}</strong>`;
    return `<li class="${icon ? "" : "plain"}">${agent && !focus ? `<button type="button" data-agent="${agent.name}">${inside}</button>` : `<div>${inside}</div>`}</li>`;
  }).join("");
}

/** The year as the app draws it: a square a day, a bar a week or the running total, on the same 53 columns. */
function drawYear() {
  const list = pool(), daily = dailyOf(list, YEAR), chart = $("year");
  const first = new Intl.Locale(page.lang).getWeekInfo?.().firstDay ?? 7;
  const lead = (dateAgo(YEAR - 1).getDay() - first + 7) % 7, columns = Math.ceil((lead + YEAR) / 7);
  const weeks = Array.from({ length: columns }, (_, column) => daily.slice(Math.max(column * 7 - lead, 0), (column + 1) * 7 - lead));
  // Four steps by the quarters of the days with work, so one enormous day does not flatten the year.
  const worked = daily.map((day) => day.used).filter(Boolean).sort((a, b) => a - b);
  const step = (used) => used ? 1 + [.25, .5, .75].filter((part) => used > worked[Math.floor(worked.length * part)]).length : 0;
  const say = (text, used) => `${text} · ${put(words.tokens, tokens(used))}`;
  chart.className = yearView;
  chart.style.setProperty("--columns", columns);
  let running = 0;
  const totals = daily.map((day) => running += day.used);
  if (yearView === "daily") chart.innerHTML = `${"<b></b>".repeat(lead)}${daily.map((day) => `<i class="s${step(day.used)}"></i>`).join("")}`;
  if (yearView === "weekly") {
    const sums = weeks.map((week) => sum(week.map((day) => day.used))), top = Math.max(...sums);
    chart.innerHTML = sums.map((used) => `<i style="height:${(used / top * 100).toFixed(1)}%"></i>`).join("");
  }
  if (yearView === "cumulative") {
    const line = totals.map((used, index) => `${((index + lead) / (columns * 7) * 1000).toFixed(1)} ${(100 - used / running * 98).toFixed(2)}`).join("L");
    chart.innerHTML = `<svg viewBox="0 0 1000 100" preserveAspectRatio="none"><path class="wash" d="M${line}V100H${(lead / (columns * 7) * 1000).toFixed(1)}Z"/><path d="M${line}"/></svg>`;
  }
  readOut(chart, $("year-said"), put(words.year, tokens(running)), (event) => {
    const box = chart.getBoundingClientRect(), across = (event.clientX - box.left) / box.width * columns, column = Math.min(Math.max(Math.floor(across), 0), columns - 1);
    if (yearView === "weekly") {
      const week = weeks[column];
      return { mark: chart.children[column], text: say(week.length > 1 ? `${shortDay(week[0].ago)} – ${shortDay(week.at(-1).ago)}` : shortDay(week[0].ago), sum(week.map((day) => day.used))) };
    }
    const row = Math.min(Math.max(Math.floor((event.clientY - box.top) / box.height * 7), 0), 6);
    const index = (yearView === "daily" ? column * 7 + row : Math.round(across * 7)) - lead, day = daily[index];
    if (!day) return null;
    return yearView === "daily" ? { mark: chart.children[index + lead], text: say(shortDay(day.ago), day.used) } : { text: say(shortDay(day.ago), totals[index]) };
  });
  $("year-legend").style.visibility = yearView === "daily" ? "" : "hidden";
  const months = daily.map((day, index) => ({ date: dateAgo(day.ago), column: (index + lead) / 7 })).filter(({ date }) => date.getDate() === 1);
  $("year-months").innerHTML = months.map(({ date, column }) => `<span style="left:${(column / columns * 100).toFixed(2)}%">${new Intl.DateTimeFormat(page.lang, { month: "short" }).format(date)}</span>`).join("");

  // The split, the hours and the streaks follow the span chosen above, as they do in the app.
  const spent = list.map((agent) => [agent, sum(agent.year.slice(-span))]), all = sum(spent.map(([, used]) => used));
  const cached = sum(spent.map(([agent, used]) => used * agent.cache / 100)), output = (all - cached) * .16;
  $("kinds").innerHTML = [[words.input, all - cached - output], [words.cached, cached], [words.output, output]]
    .map(([title, used]) => `<li><span>${title}</span><b>${put(words.tokens, tokens(used))}</b><i><i style="width:${(used / all * 100).toFixed(1)}%"></i></i></li>`).join("");
  const { hours } = page.spend, peak = Math.max(...hours);
  $("hours").innerHTML = hours.map((share) => `<i style="height:${(share / peak * 100).toFixed(1)}%"></i>`).join("");
  const run = (days) => days.reduce(([now, best], day) => day.used ? [now + 1, Math.max(best, now + 1)] : [0, best], [0, 0]);
  const [streak, longest] = run(dailyOf(list, span)), shares = new Map();
  for (const { name, agent, share } of page.spend.models) for (const [owner, used] of spent) if (owner.name === agent) shares.set(name, (shares.get(name) ?? 0) + share * used);
  $("pattern").innerHTML = facts([
    [words.streak, put(words.days, streak)], [words.longest, put(words.days, longest)],
    [words.peak, `${hours.indexOf(peak)}:00`], [words.most, [...shares].sort((a, b) => b[1] - a[1])[0][0]],
  ]);
}

function look(agent) {
  focus = agent;
  if (by === (focus ? "agent" : "model")) document.querySelector(`#spend [data-set='{"by":"${focus ? "model" : "agent"}"}']`).click();
  document.querySelector(`#spend [data-set='{"by":"agent"}']`).hidden = !!focus;
  document.querySelectorAll(".back").forEach((back) => {
    back.hidden = !focus;
    if (focus) back.innerHTML = `<svg viewBox="0 0 8 12" aria-hidden="true"><path d="M6.5 1.5 2 6l4.5 4.5"/></svg>${words.allAgents}<em>·</em>${symbol(focus.icon)}<b>${focus.name}</b>`;
  });
  drawSpend();
  drawYear();
}
$("spend-rows").addEventListener("click", (event) => {
  const name = event.target.closest("button")?.dataset.agent;
  if (name) { look(agents.find((agent) => agent.name === name)); document.querySelector("#spend .back").focus({ focusVisible: false, preventScroll: true }); }
});
document.querySelectorAll(".back").forEach((back) => back.addEventListener("click", () => look(null)));
$("spend").addEventListener("choice", ({ detail }) => { span = detail.span ?? span; by = detail.by ?? by; drawSpend(); drawYear(); });
$("activity").addEventListener("choice", ({ detail }) => { yearView = detail.year; drawYear(); });
drawSpend();
drawYear();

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
for (const menu of document.querySelectorAll(".drop")) {
  document.addEventListener("click", (event) => { if (!menu.contains(event.target)) menu.open = false; });
  menu.addEventListener("keydown", (event) => { if (event.key === "Escape") { menu.open = false; menu.firstElementChild.focus(); } });
}

// The appearance is the system's until the reader chooses one; `paint` is in the page's head.
const markTheme = () => {
  const choice = window.paint();
  document.querySelectorAll("#theme button").forEach((button) => button.setAttribute("aria-pressed", button.dataset.theme === choice));
};
$("theme").addEventListener("click", (event) => {
  const choice = event.target.closest("button")?.dataset.theme;
  if (!choice) return;
  try {
    if (choice === "system") localStorage.removeItem("theme"); else localStorage.setItem("theme", choice);
  } catch {}
  markTheme();
  $("theme").open = false;
  $("theme").firstElementChild.focus({ focusVisible: false });
});
addEventListener("storage", markTheme);
markTheme();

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
