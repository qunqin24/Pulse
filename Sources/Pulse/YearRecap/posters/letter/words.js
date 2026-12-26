import { best, days } from "../../shared/data.js";
import { T, language } from "../../shared/words.js";
import zhHans from "./words/zh-Hans.js";
import zhHant from "./words/zh-Hant.js";
import en from "./words/en.js";
import ja from "./words/ja.js";
import ko from "./words/ko.js";
import ru from "./words/ru.js";
import { COMMITS } from "./commits.js";
/** The author's commits within one of the reader's days, as hours of that day by the reader's clock: the table is in the author's time, UTC+8. */
function during(day) {
  const from = +new Date(2026, 0, 1 + day), to = +new Date(2026, 0, 2 + day);
  return [day - 1, day, day + 1].flatMap((d) => (COMMITS[d] ?? []).map((m) => Date.UTC(2026, 0, 1 + d, -8, m))).filter((t) => t >= from && t < to).map((t) => (t - from) / 36e5);
}
/** The hour both were at work, the reader's heaviest if there are several, or nothing. */
function shared({ hours, commits }) { return [...new Set(commits.map(Math.floor))].filter((h) => hours[h] > 0).sort((a, b) => hours[b] - hours[a])[0]; }
/** The reader's busiest day on which the author worked too, or nothing: then the letter goes without that sheet. */
const together = globalThis.PULSE_YEAR.busiest?.map((x) => ({ ...x, commits: during(x.at) })).find((x) => x.commits.length);
export const DAY = together && { ...together, date: T.date(days[together.at]), tokens: days[together.at].tokens, shared: shared(together) };

/** What the letter says, in the reader's language: `words/zh-Hans.js` is the author's own, the others are translated from it.
    The figures and dates in the pictures are the project's real ones, read from GitHub on 2026-12-26. */
export const L = { "zh-Hans": zhHans, "zh-Hant": zhHant, en, ja, ko, ru }[language];
/** One sheet for each part of the letter, with its picture of the same name in `art.js`. */
export const SHEETS = Object.entries(L.say).filter(([art]) => DAY || art !== "day").map(([art, say]) => ({ art, say: art === "day" ? say(DAY.date, DAY.at === best.at, DAY.commits.length, DAY.shared === undefined ? null : T.hour(DAY.shared)) : say }));
/** The song to read it with. It is opened in the reader's own music app: Pulse has no licence to carry it.
    Each is [name, the app's own link, the same song on the web]. NetEase, for readers of simplified Chinese, takes the
    link its own web player makes, a JSON in base64, and starts playing. Apple Music opens at the song, in a shop of the
    reader's language; the Korean and Russian shops do not have it, so those readers are sent to the American one. */
const shop = `music.apple.com/${{ "zh-Hans": "cn", "zh-Hant": "tw", ja: "jp" }[language] ?? "us"}/album/1612443018?i=1612443035`;
export const SONG = { name: "Loom", by: "Ólafur Arnalds · Reykjavík Recording Orchestra", links: [
  language === "zh-Hans" && ["网易云音乐", "orpheus://" + btoa(JSON.stringify({ type: "song", id: "1933807067", cmd: "play" })), "https://music.163.com/song?id=1933807067"],
  ["Apple Music", `music://${shop}`, `https://${shop}`],
].filter(Boolean) };
/** New stars a day from 30 August, the day Pulse was published. 713 in all. */
export const STARS = `2026-08-30:1 2026-08-31:5 2026-09-01:18 2026-09-02:6 2026-09-03:8 2026-09-04:6 2026-09-05:10 2026-09-06:8 2026-09-07:4 2026-09-08:3 2026-09-09:2 2026-09-10:2 2026-09-11:9 2026-09-12:6 2026-09-13:5 2026-09-14:8 2026-09-15:2 2026-09-16:1 2026-09-17:25 2026-09-18:20 2026-09-19:8 2026-09-20:197 2026-09-21:40 2026-09-22:12 2026-09-23:10 2026-09-24:19 2026-09-25:16 2026-09-26:13 2026-09-27:3 2026-09-28:2 2026-09-29:6 2026-09-30:5 2026-10-01:3 2026-10-03:6 2026-10-04:6 2026-10-05:4 2026-10-06:5 2026-10-08:2 2026-10-09:4 2026-10-10:2 2026-10-11:2 2026-10-12:5 2026-10-13:9 2026-10-14:13 2026-10-15:4 2026-10-16:9 2026-10-17:2 2026-10-18:3 2026-10-19:5 2026-10-20:4 2026-10-21:8 2026-10-22:3 2026-10-23:3 2026-10-24:3 2026-10-26:4 2026-10-27:2 2026-10-28:6 2026-10-29:2 2026-10-30:3 2026-10-31:2 2026-11-01:2 2026-11-02:4 2026-11-03:5 2026-11-04:2 2026-11-05:1 2026-11-06:1 2026-11-07:1 2026-11-08:1 2026-11-09:2 2026-11-11:1 2026-11-12:1 2026-11-13:1 2026-11-14:2 2026-11-15:1 2026-11-16:2 2026-11-17:2 2026-11-18:2 2026-11-19:3 2026-11-20:1 2026-11-22:1 2026-11-24:2 2026-11-25:6 2026-11-26:4 2026-11-27:7 2026-11-28:7 2026-11-29:1 2026-11-30:3 2026-12-01:2 2026-12-02:1 2026-12-04:3 2026-12-05:2 2026-12-06:5 2026-12-07:3 2026-12-08:3 2026-12-09:3 2026-12-11:1 2026-12-12:2 2026-12-13:1 2026-12-14:2 2026-12-15:3 2026-12-16:1 2026-12-17:1 2026-12-19:1 2026-12-21:1 2026-12-22:4 2026-12-23:2 2026-12-24:1 2026-12-25:1`.split(" ").map((s) => { const [day, n] = s.split(":"); return { at: Math.round((Date.parse(day) - Date.parse("2026-08-30")) / 864e5), n: +n }; });
export const HELPERS = ["tech-zjf", "Drswith", "frankliness", "lexleizou", "guanbear", "Jiar", "sunny0826", "tyler4400", "ChenZiHong-Gavin", "winstik13", "madebyjun", "Violet-Amethyst", "Steven-oyjb", "Edfghdrtxxx", "RoacherM", "Hill-1024", "GinWU05", "mondary", "a1exsun"];
