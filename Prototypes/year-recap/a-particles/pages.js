// What each page says, written from the year's data. `data-in` is when a piece arrives, `data-out` when it goes.
import * as D from "./data.js";
const { big, label } = D, count = (n) => n.toLocaleString("en-US");
const facts = (list, at, step = .08) => list.map(([value, name], i) => `<div data-in="${(at + i * step).toFixed(2)}"><b>${value}</b><span>${name}</span></div>`).join("");
const LEAD = D.models[0], TOOL = D.tools[0], WORK = D.projects[0];
const leading = D.leaders.filter((x) => x === LEAD).length, weekBest = D.weekdays.indexOf(Math.max(...D.weekdays)), heat = ["#2a2a2e", "#48571a", "#77921c", "#9dc41a", "#c8f03c"];
const milestones = [
  [D.days.find((x) => x.tokens), "今年的第一次会话", "从 pulse 项目开始"],
  [D.reached(100), "累计用量达到 1 亿", "用了 11 天"],
  [D.day(3, 12), "第一次使用 GPT-5.6 Sol", "到 5 月，它成了当月的主力模型"],
  [D.reached(1000), "累计用量达到 10 亿", `当天用了 ${big(D.reached(1000).tokens)}`],
  [D.day(5, 21), "第 1000 次会话", "同一天新建了项目 web-kit"],
  [D.day(8, 13), "全年最长的一次会话", "持续 3 小时 52 分钟，项目是 agent-lab"],
  [D.reached(5000), "累计用量达到 50 亿", `前 10 亿用了 ${D.reached(1000).at + 1} 天，这 40 亿用了 ${D.reached(5000).at - D.reached(1000).at} 天`],
];
milestones[1][2] = `距离年初只有 ${milestones[1][0].at + 1} 天`;
export const stops = milestones.map((_, i) => 1.1 + i * .55);

export const pages = {
  total: `
    <p class="lead" data-chars=".55" style="top:160px">这一年，<br>你和 AI 一共用了</p>
    <div id="total" style="top:408px"><span id="reels"></span><b>亿</b></div>
    <p class="unit" data-in="2.5" style="top:836px">token</p>
    <div class="versus" style="top:968px">
      <div data-in="3.0"><span>2025 年</span><i data-grow="3.1" style="width:${D.before / D.total * 600}px"></i><b>${big(D.before)}</b></div>
      <div data-in="3.15"><span>2026 年</span><i data-grow="3.25" style="width:600px"></i><b>${big(D.total)}</b></div>
      <em data-in="3.9">日均增长 140%</em>
    </div>
    <div class="parts" style="top:1240px"><h3 data-in="4.1">这些 token 的构成</h3>
      <div class="bar" data-grow="4.2">${D.parts.map(([, v], i) => `<i style="flex:${v};background:${["var(--ink)", "#5c5c57", "#9dc41a", "#fff"][i]}"></i>`).join("")}</div>
      <div class="legend">${D.parts.map(([n, v], i) => `<div data-in="${4.4 + i * .08}"><i style="background:${["var(--ink)", "#5c5c57", "#9dc41a", "#fff"][i]}"></i>${n}<b>${big(v)}</b></div>`).join("")}</div></div>
    <div class="facts four" style="top:1610px">${facts([[big(D.total / 365), "平均每天"], [big(D.total / 525600), "平均每分钟"], [count(D.sessions), "次会话"], [(D.sessions / D.active).toFixed(1), "活跃日平均会话"]], 5.0)}</div>`,

  city: `
    <p class="lead" data-chars=".5" data-out="5.5" style="top:160px">365 天里，<br>有 <em>${D.active} 天</em>你都在</p>
    <p class="lead" data-chars="5.9" style="top:160px">最忙的一天，<br>是 <em>${label(D.best)}</em></p>
    <div id="months">${D.months.map((_, m) => `<span>${m + 1} 月</span>`).join("")}</div>
    <div id="pin"><i></i><span><b>${big(D.best.tokens)}</b> token</span></div>
    <div class="sheet low" data-in="2.4" data-out="5.3">${facts([["84%", "的日子有使用记录"], ["24 天", "最长连续使用"], [big(D.total / D.active), "活跃日平均用量"]], 2.5)}</div>
    <div class="sheet" data-in="6.7">${facts([["27 次", "会话，平时约 10 次"], ["$74", "按 API 价格估算"], [`${(D.best.tokens / (D.total / D.active)).toFixed(1)} 倍`, "于活跃日平均用量"], ["22:00", "当天最忙的时段"], ["62%", "来自 Claude Opus"], ["pulse", "当天用量最多的项目"]], 6.8)}</div>`,

  months: `
    <p class="lead" data-chars=".5" style="top:160px">有 <span class="chip" data-pop=".45">${leading} 个月</span>，<br>${LEAD.name} 是主力</p>
    <div class="year">${D.months.map((v, m) => { const x = D.leaders[m], at = 1 + m * .11; return `<div data-in="${at}"><span>${m + 1} 月</span><b>${x.name}</b><small>占当月 ${Math.round(x.months[m] / v * 100)}%</small><strong>${big(v)}</strong><u><i data-grow="${at + .1}" style="width:${v / 840 * 100}%"><s style="width:${x.months[m] / v * 100}%"></s></i></u></div>`; }).join("")}</div>
    <p class="key" data-in="2.9" style="top:1826px"><i style="background:var(--ink)"></i>当月主力模型<i style="background:#7f9c22"></i>其他模型</p>`,

  hours: `
    <p class="lead mid" data-chars="3.7" style="top:150px">夜里 <em>11 点</em>，你最忙</p>
    <p class="sub mid" data-in="4.2" style="top:285px">51% 的用量在 21 点到次日 1 点之间</p>
    <div id="dialText" data-in="2.6">${[0, 6, 12, 18].map((h) => `<span style="left:${540 + Math.sin(h / 24 * 2 * Math.PI) * 196}px;top:${925 - Math.cos(h / 24 * 2 * Math.PI) * 196}px">${h}</span>`).join("")}</div>
    <canvas class="robot" id="nightBot" style="left:395px;top:740px;width:290px;height:290px"></canvas>
    <div id="clock">0</div>
    <div class="quarters">${["凌晨", "上午", "下午", "晚上"].map((n, i) => `<div data-in="${4.6 + i * .1}" class="${i === 3 ? "hot" : ""}"><b>${D.quarters[i]}%</b><span>${n} ${i * 6}–${i * 6 + 6} 点</span></div>`).join("")}</div>
    <div class="week"><p data-in="5.1">${D.WEEK[weekBest]}用得最多，平均 ${big(D.weekdays[weekBest])}</p><div>${D.weekdays.map((v, i) => `<div data-in="${5.2 + i * .06}"><i data-rise="${5.2 + i * .06}" style="height:${v / Math.max(...D.weekdays) * 130}px;${i === weekBest ? "background:var(--lime)" : ""}"></i><span>${D.WEEK[i][1]}</span></div>`).join("")}</div></div>`,

  night: `
    <p class="lead mid" data-chars="1.25" style="top:880px">最晚的一次，你忙到</p>
    <div id="late">21:00</div>
    <p class="sub mid" data-in="3.1" style="top:1262px">${label(D.day(6, 18))}，${D.WEEK[D.day(6, 18).weekday]}凌晨</p>
    <div class="facts four dark" style="top:1375px">${facts([["1240 万", "那一晚的用量"], ["9 次", "会话"], ["pulse", "项目"], ["7.6 小时", "从晚上 9 点算起"]], 3.2)}</div>
    <div class="nights"><p data-in="4.0">这一年有 <b>112 个夜晚</b>，你工作到了零点以后</p>${[["11 月 4 日", "3:52", "agent-lab", 232], ["9 月 25 日", "3:21", "pulse", 201], ["7 月 9 日", "2:58", "pulse", 178]].map(([d, t, p, v], i) => `<div data-in="${4.2 + i * .12}"><span>${d}</span><u><i data-grow="${4.3 + i * .12}" style="width:${v / 277 * 100}%"></i></u><b>${t}</b><small>${p}</small></div>`).join("")}</div>`,

  models: `
    <p class="lead" data-chars=".5" style="top:160px">你用得最多的模型，<br>是 <em>${LEAD.name}</em></p>
    <div id="discs"></div>
    <div class="rank">${D.models.map((x, i) => `<div data-in="${4.2 + i * .12}"><strong>${i + 1}</strong><p><b>${x.name}</b><span>用了 ${x.used} 天，${x.top + 1} 月用得最多</span></p><p class="end"><b>${big(D.total * x.share / 100)}</b><span>$${count(x.cost)}</span></p></div>`).join("")}</div>
    <p class="note" data-in="5.2" style="top:1840px">金额按 API 价格估算</p>`,

  tools: `
    <p class="lead" data-chars=".5" style="top:160px">和你搭档最久的工具，<br>是 <em>${TOOL.name}</em></p>
    <div class="tools">${D.tools.map((x, i) => `<div><header data-in="${.9 + i * .25}"><b>${x.name}</b><span>${x.used} 天</span><strong>${x.share}%</strong></header><div class="cells">${x.months.map((v, m) => `<i data-pop="${(1.1 + i * .25 + m * .05).toFixed(2)}" style="background:${heat[v ? Math.min(4, 1 + Math.floor((v / 500) ** .6 * 4)) : 0]}"></i>`).join("")}</div><footer data-in="${1.5 + i * .25}">${big(D.total * x.share / 100)} token，${x.months.indexOf(Math.max(...x.months)) + 1} 月用得最多</footer></div>`).join("")}<div class="axis" data-in="2.6">${D.months.map((_, m) => `<span>${m + 1}</span>`).join("")}</div></div>
    <div class="facts" style="top:1700px">${facts([["131 天", "同一天用两种以上"], ["4 种", "用过的工具"], ["3 月", "开始使用 Codex"]], 3.1)}</div>`,

  projects: `
    <div id="rows"></div>
    <div id="project"><div id="projectTop"><p data-in="1.5">你投入最多的项目</p><h2 data-chars="1.65">${WORK.name}</h2><p data-in="2.1"><b>${WORK.share}%</b> 的用量，<b>${WORK.sessions}</b> 次会话，<b>${WORK.used}</b> 天</p></div>
      <div class="works">${D.projects.slice(1).map((x, i) => `<div data-in="${4.1 + i * .13}"><strong>${i + 2}</strong><p><b>${x.name}</b><span>${x.sessions} 次会话，${x.used} 天</span></p><em>${big(D.total * x.share / 100)}</em><u><i data-grow="${4.2 + i * .13}" style="width:${x.share / WORK.share * 100}%"></i></u></div>`).join("")}<footer data-in="4.9">全年共在 17 个项目里用过 AI，其余 12 个占 7%</footer></div></div>`,

  moments: `
    <p class="lead" data-chars=".5" style="top:160px">这一年的<br><em>${milestones.length} 个</em>重要时刻</p>
    <div id="line"><i></i></div><canvas class="robot" id="walkBot"></canvas>
    <div class="moments">${milestones.map(([x, title, more], i) => `<div style="top:${470 + i * 196}px"><i data-pop="${stops[i]}"></i><time data-in="${stops[i]}">${label(x)}</time><p data-in="${stops[i] + .08}"><b>${title}</b><span>${more}</span></p></div>`).join("")}</div>`,

  money: `<p class="t1">按 API 价格估算，这些用量值</p><p class="t2">$0</p><p class="paid">订阅花了 $${count(D.paid)}</p><p class="t3">相当于订阅价的</p><p class="t4">4.1<small>倍</small></p>
    <div class="costs" data-in="5.0"><h3>花在哪些模型上</h3><div class="bar" data-grow="5.1">${D.models.map((x, i) => `<i style="flex:${x.cost};background:${["var(--ink)", "#5c5c57", "#7f9c22", "#fff", "#ddf290"][i]}"></i>`).join("")}</div><p>${D.models.slice(0, 3).map((x, i) => `<span><i style="background:${["var(--ink)", "#5c5c57", "#7f9c22"][i]}"></i>${x.name} <b>$${count(x.cost)}</b></span>`).join("")}</p></div>
    <div class="facts four" style="top:1600px">${facts([["$3,120", "缓存节省的金额"], ["89%", "缓存命中率"], [`$${(D.cost / D.active).toFixed(0)}`, "活跃日平均"], [`$${(D.cost / D.total).toFixed(2)}`, "每 100 万 token"]], 5.5)}</div>
    <p class="note" data-in="5.9" style="top:1822px">示例数据，金额按 API 价格估算</p>`,

  card: `
    <header><img src="../site/icon.png" alt=""><b>Pulse</b><span>2026 年度回顾</span></header>
    <canvas class="robot" id="cardBot"></canvas>
    <div class="who"><p>你是</p><h2>夜间型</h2><p>51% 的用量在 21 点到 1 点</p></div>
    <div class="sum"><p><span>全年 token 用量</span><b>${big(D.total)}</b></p><em>日均增长 140%</em></div>
    <div class="spark">${D.months.map((v, m) => `<div><i style="height:${v / 840 * 132}px" class="${m === 8 ? "hot" : ""}"></i><span>${m + 1}</span></div>`).join("")}</div>
    <div class="grid">${[["使用天数", D.active], ["最长连续", "24 天"], ["会话", count(D.sessions)], ["最忙时段", "23 点"], ["最晚一次", "4:37"], ["API 估算", `$${count(D.cost)}`]].map(([n, v]) => `<div><span>${n}</span><b>${v}</b></div>`).join("")}</div>
    <div class="tops"><div><span>最常用的模型</span>${D.models.slice(0, 3).map((x, i) => `<p><i>${i + 1}</i>${x.name}<b>${x.share}%</b></p>`).join("")}</div><div><span>最常用的工具</span>${D.tools.slice(0, 3).map((x, i) => `<p><i>${i + 1}</i>${x.name}<b>${x.share}%</b></p>`).join("")}</div></div>
    <footer><span>用 Pulse 生成你的年度回顾</span><b>qunqin24.github.io/Pulse</b></footer><i class="foil"></i>`,
};
