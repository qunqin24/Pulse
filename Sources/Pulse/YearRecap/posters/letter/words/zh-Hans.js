// 简体中文: the letter in its author's own words. The other languages are translated from this one, sheet by sheet.
// One entry is one sheet, a string to a paragraph; the words between two asterisks are gone over with a marker.
export default {
  say: {
    post: ["Pulse 的故事，始于一张偶然刷到的设计图。", "那天，我*一眼就喜欢上了它*。"],
    look: ["我想，如果只需要往旁边瞟一眼，就能随时知道自己的几个 AI Coding 套餐还剩多少额度，那该多好。", "于是，我决定*亲手把它做出来*。"],
    early: ["现在回头看看，最初的 Pulse 还有许多不成熟的地方。", "不过，*故事总要有个开头*。"],
    crowd: ["和我以前做过的许多小工具一样，最初，我只是想解决自己的问题。", "我没有想到，它后来会被*这么多人使用*。"],
    firsts: ["第一次看到突然增长的 Star。", "第一次看到陌生人推荐 Pulse。", "第一次收到别人提交的 PR。", "这些小小的瞬间，*都曾让我开心很久*。"],
    day: (date, most, n, hour) => [most ? `${date}，是你今年最忙的一天。` : `${date}，是你今年很忙的一天。`, n === 1 ? "那一天，我给 Pulse 提交了一次代码，或许正在修复某个烦人的 Bug。" : n < 20 ? `那一天，我给 Pulse 提交了 ${n} 次代码，或许在开发某个新功能，或许在修复某个烦人的 Bug。` : `那一天，我也忙得停不下来，给 Pulse 提交了 ${n} 次代码。`, `我们互不相识，却*在同一${hour ? `个${hour.join(" ")}多` : "天里"}*，各自忙着自己的事。`],
    ideas: ["这一年，我有过许多想法。", "其中一些成为了你今天看到的功能，还有一些，在反复思考之后被我放弃了。", "有些甚至*只存在过我的脑海里*。"],
    ports: ["我也有过迷茫，犹豫过要不要继续维护，思考过要不要为 Windows 用户做些什么。", "直到后来，我看到有人主动开始制作 Windows 移植版。", "那一刻，*我真的很感动*。", "现在，Windows 版*已经在开发了*。"],
    relay: ["曾经，我因为喜欢别人的作品，而创造了 Pulse。", "如今，也有人因为喜欢 Pulse，而开始了自己的创作。", "*就像当初的我一样*。"],
    open: ["作为一款可能接触敏感信息的工具，我希望 Pulse 的每一位用户，都能够看清它在自己的电脑上做了什么。", "所以，我希望它*始终保持开源*。"],
    names: ["这是我第一个开源、并且决定长期维护的小工具。我希望它能够*一直免费地陪伴大家*。", "*谢谢每一位*为 Pulse 贡献代码、提出建议、反馈问题，以及默默使用它的人。"],
    capsule: ["2026 年就要结束了。", "在告别这一年之前，要不要给 2027 年的自己*留下一句话*？"],
    year: ["很高兴，在这一年与你相遇。", "希望新的一年里，我们都有喜欢的事情去做，有值得期待的明天，也有一些可以留给自己的时间。", "愿我们在 2027 年，都比今年过得更好。", "*新年快乐*。"],
  },
  // What the pictures say.
  post: ["Vinz 在 X 上发布的界面概念图", "Vinz 的概念设计，2026 年 8 月 27 日", "查看原帖"], limits: ["5 小时", "每周"], prints: ["Demo 版的设置页面", "第一版 Demo", "8 月 30 日，正式公开"],
  tokens: (v) => `${v} token`, star: "个 Star", crowd: "中间是我，周围是大家点亮的 713 颗 Star", rise: ["9 月 20 日", "一天 +197"], request: ["第一条 PR", "公开的第二天"], since: "2026 年 8 月 30 日到 12 月 25 日",
  day: ["你", "我"], commits: (n) => `${n} 次提交`, ideas: ["小机器人", "Token 消耗", "通知", "年度回顾", "最早的动画图标"], ports: ["Pulse-win（Go）", "Electron 移植"], community: "来自社区的两个 Windows 移植，2026 年 11 月", preview: ["Pulse 的 Windows 预览版，预计 2027 年 1 月", "查看进度"],
  relay: [["别人的设计"], ["Pulse"], ["新的作品"]], source: "Pulse 真实的源代码：以只读方式打开", everyone: "每一位用户", reset: "新的一年，已重置",
  // What is around it.
  label: "开发者的信", unseal: "点一下拆开", song: "♪ 建议配着这首歌读", online: "没有打开？在网页上听", next: "点一下继续", hold: "点一下继续，按住暂停", close: "收起", sign: "Pulse 的作者　qunqin", last: "收好这封信",
  capsule: { ask: "写给 2027 年的自己", seal: "封进信封", again: "重新写", skip: "不写了", goOn: "继续", stamp: "2027 年 12 月打开", note: "只保存在这台电脑上，不会上传", kept: "你已经写过一句话了，明年的年度回顾会把它还给你" },
};
