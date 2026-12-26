// 简体中文. The other languages are written from this one, key by key, not converted.
import { year } from "../data.js";
import { trim, group, myriads } from "../figures.js";
const words = {
  weekdays: ["周一", "周二", "周三", "周四", "周五", "周六", "周日"], weekday: ["一", "二", "三", "四", "五", "六", "日"],
  /** A count as a number and its unit, as the app writes it: 68 亿, 5,100 万. */
  figure: myriads("万", "亿", "万亿"),
  join: (n, u) => u ? `${n} ${u}` : n,
  date: (x) => `${x.m + 1} 月 ${x.d} 日`, month: (m) => `${m + 1} 月`, days: (n) => `${group(n)} 天`, times: (n) => `${group(n)} 次`,
  ratio: (v) => v < 10 ? trim(v, 1) : group(v), multiple: (v) => `${words.ratio(v)} 倍`, longDate: (x) => `${words.date(x)}${words.weekdays[x.weekday]}`,
  /** An hour of the day in words, in two parts that may be set apart. */
  hour: (h) => [h < 5 ? "凌晨" : h < 9 ? "早上" : h < 12 ? "上午" : h < 13 ? "中午" : h < 18 ? "下午" : h < 21 ? "晚上" : "夜里", `${h > 12 ? h - 12 : h || 12} 点`],
  span: ({ from, to }) => `${from} 点到${to <= from ? "次日 " : " "}${to} 点`,
  html: "zh-CN", start: "开始播放", sound: "建议打开声音", soundLabel: "声音", goesOn: "不选也会继续", share: "复制图片", theme: "换个颜色", summary: "‹ 返回总结", replay: "重播", copied: "图片已复制", failed: "图片没有复制成功", letter: "还有一封信",
  title: ["你", "和", "AI", "的", "这一年"], subtitle: "Pulse 年度回顾", covers: (a, b, running) => running ? `截至 ${b.m + 1} 月 ${b.d} 日` : `${year}.${String(a.m + 1).padStart(2, "0")}.${String(a.d).padStart(2, "0")} – 12.31`,
  total: "你和 AI 用了这么多 token", compared: (y) => `日均用量，与 ${y} 年相比`, parts: ["读取缓存", "写入缓存", "新的输入", "模型输出"],
  perYear: (y) => `${y} 年日均`, yearBefore: (y, n) => `${y} 年，共 ${group(n)} 天`, perDay: "平均每天", perMinute: "平均每分钟", sessions: "会话",
  came: (n) => [`${n}`, "天，", "你来了"], cameDays: (n) => words.days(n), busiest: "最忙的一天，", usedShare: "的日子有使用记录", streak: "最长连续使用", perActive: "活跃日平均用量", legend: "每条线代表一天，线越粗，用量越高",
  best: { sessions: (n) => n ? `会话，平时约 ${n} 次` : "会话", cost: "按 API 价格估算", over: "于活跃日平均", hour: "当天最忙的时段", from: (name) => `来自 ${name}`, project: "用量最多的项目" }, scrub: "按住条形码左右滑动，查看每一天", none: "这天没有使用",
  lead: (n) => [`${n} 个月`, "的主力，"], leadIs: (name) => ["都是", name], leadLine: (list) => list.map(([name, n]) => `${name} ${n} 个月`).join("，"), tiles: "标志越大，用量越高；百分比是主力模型当月的占比", idle: "没有使用", unknown: "没有记录",
  oclock: (h) => `${h} 点`, ofDay: "占全天用量", youPeak: (h) => [words.hour(h).map((s, i) => i ? `${s}，` : s), ["你最忙"]], within: (core) => `在 ${words.span(core)}`, quarters: ["凌晨 0–6 点", "上午 6–12 点", "下午 12–18 点", "晚上 18–24 点"],
  weekdayTop: (w, v) => `${words.weekdays[w]}用得最多，平均 ${v} token；圆越大，用量越高`,
  latest: (x, minute) => `${minute < 1740 ? "" : "通宵到 "}${words.date(x)}${words.weekdays[x.weekday]}${minute < 1440 ? "夜里" : minute < 1740 ? "凌晨" : "早上"}，全年最晚的一次`, night: "那一晚的用量", lasted: (h) => `${trim(h, 1)} 小时`, since: (h) => `从${words.hour(h).join(" ")}算起`, nights: (n) => `全年有 ${n} 个夜晚过了零点`,
  askLate: "猜猜看，你最晚用到几点？", askBack: "猜猜看，你用回了几倍订阅费？", right: "猜对了", wrong: (s) => `你猜的是 ${s}`, score: "猜中",
  ahead: ["跑在", "最前面"], modelMonth: (n, m) => `${n} 天，${m + 1} 月用得最多`, estimate: "金额按 API 价格估算",
  toolLine: (n, v, m) => `${n} 天，${v} token，${m + 1} 月用得最多`, toolShort: (share, n) => `${share}，${n} 天`, tall: "字越高，用得越多", together: "同一天用两种以上", kinds: (n) => `${n} 种`, toolCount: "用过的工具", began: (name) => `开始使用 ${name}`,
  year: "这一年，", making: ["你在做", "什么？"], mostOn: "投入最多的", projectIs: (name) => ["项目是", name], projectLine: (s, n) => `${group(s)} 次会话，${n} 天`, projects: (n, rest, share, none) => (rest > 0 ? `全年在 ${n} 个项目里用过 AI，其余 ${rest} 个占 ${share}` : `全年在 ${n} 个项目里用过 AI`) + (none ? `，未归入项目的占 ${none}` : ""),
  route: (n) => [`${year}`, "号线，", `${n} 站`], halves: (a, b) => `前一半用量用了 ${a} 天，后一半用了 ${b} 天`,
  stop: { first: (x) => ["今年第一次使用", x.name ? `从 ${x.name} 开始` : "从这一天开始"], tokens: (x, v, d) => [`累计 ${v} token`, `今年的第 ${d} 天`], model: (x) => [`初次使用 ${x.name}`, `${x.month + 1} 月成为当月主力`], tool: (x) => [`开始使用 ${x.name}`, "多了一个新工具"], sessions: (x) => [`第 ${group(x.count)} 次会话`, "今年新开始的会话"], longest: (x, v) => ["用量最多的一次会话", x.name ? `${v} token，${x.name}` : `${v} token`] },
  paidOnce: "花了一份钱", paid: (running) => running ? "今年到现在的订阅费" : "全年订阅费", back: (v) => `用回了 ${trim(v, 1)} 份`, multipleUnit: "倍", spent: (partial, running) => partial ? "按 API 价格估算，部分模型没有价格" : running ? "按 API 价格估算的今年用量" : "按 API 价格估算的全年用量", saved: "缓存节省", hit: "缓存命中率", activeCost: "活跃日平均", perMillion: "每百万 token",
  youAre: "你是", personas: { nightOwl: "夜间型", earlyBird: "早起型", dayShift: "白天型", allDay: "多时段型" }, personaLine: (share, core) => `${share} 的用量在 ${words.span(core)}之间`, spreadLine: (share, core) => `没有哪个时段过半，最集中的是 ${words.span(core)}，占 ${share}`, plainLine: (n, v) => `${n} 天里，你和 AI 用了 ${v} token`,
  card: { tokens: "token 用量", days: "使用天数", sessions: "次会话", streak: "最长连续", late: "最晚一次", back: "用量与订阅费之比", cost: "按 API 价格估算", projects: "个项目", models: "模型", tools: "种工具" }, rows: ["模型", "工具", "项目"],
  holiday: { lunarNewYearsEve: "除夕", newYearsDay: "元旦", christmas: "圣诞节", on: (name) => [`${name}那天，`], too: ["你也在。"], used: "当天的 token 用量" },
  away: { gap: (n) => ["停了", `${n}`, "天"], line: (n) => `停了 ${n} 天，`, date: (x) => [words.date(x), "，"], back: ["你回来了。"], quiet: "没有使用", after: "回来以后的使用天数" },
  weekend: { free: (n) => [`${n} 个周末，`], kept: (whole) => [whole ? "你都留给了自己。" : "你留给了自己。"], count: (n) => `${n} 个`, name: (whole, all) => whole ? "周末，一天都没有使用" : `周末没有使用，全年 ${all} 个`, week: "工作日的使用天数" },
  one: { only: ["这一年，", "你只用了"], days: "使用天数", months: (n) => `${n} 个月`, steady: "每个月都在用", used: "用过的月份" },
  robots: { controller: "游戏手柄", barbell: "杠铃", mug: "杯子", lightbulb: "灯泡", chat: "对话气泡", sprout: "嫩芽", "watering-can": "洒水壶", book: "书", brain: "大脑", bull: "公牛", bunny: "兔子", camera: "相机", cat: "猫", cloud: "云朵", egg: "蛋", ghost: "幽灵", magnifier: "放大镜", "paint-brush": "画笔", palette: "调色板", rocket: "火箭", shield: "盾牌", star: "星星", "witch-hat": "巫师帽" },
  /** The eggs' cards. One in ten and one in a hundred are said in words: they follow `odds` in bot.js by hand. */
  mayDraw: "??% 彩蛋",
  eggs: {
    pixel: { tier: "特殊彩蛋", name: "像素", drew: "恭喜你，抽到了十里挑一的像素风", words: ["画质变低了，", "运气变高了。"] },
    glow: { tier: "特殊彩蛋", name: "萤火", drew: "恭喜你，抽到了暗处发亮的萤火色", words: ["灯一关，", "好运就亮了。"] },
    gold: { tier: "稀有彩蛋", name: "鎏金", drew: "恭喜你，抽到了难得一见的鎏金色", words: ["是金子总会发光，", "这次轮到了你。"] },
    rainbow: { tier: "隐藏彩蛋", name: "彩虹", drew: "恭喜你，抽到了百里挑一的彩虹色", words: ["无数次随机里，", "这一次偏向了你。"] },
    faded: { tier: "降级彩蛋", name: "彩边", drew: "不好意思，彩虹降级了，但这款更少见", words: ["彩虹没留住，", "好歹留了一道边。"] },
  },
  odds: (egg) => `${egg}的基础概率`, falling: "由彩虹降级的概率", turned: (from, to) => `恭喜你，${from}当场升级成了${to}`, turning: (from) => `由${from}升级的概率`, drawn: (egg, robot) => `${egg ?? ""}${robot}`, once: (egg, robot, n) => `恰好是${egg}配${robot}，平均 ${group(n)} 次才出现一次`,
  photo: { wait: ["先别走，", "还没合影呢"], centre: "C 位", title: (y) => `${y} 年度大合影`, whose: (whose) => `站在 C 位的，是你抽到的${whose}`, found: "被你等到了", hidden: "这是年度回顾的隐藏结局" },
};
export default words;
