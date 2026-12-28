// Everything a page says, in the reader's language. One file for each in `words/`, with the same keys.
import { clamp } from "./data.js";
import { trim, group, clock24 } from "./figures.js";
import zhHans from "./words/zh-Hans.js";
import zhHant from "./words/zh-Hant.js";
import en from "./words/en.js";
import ja from "./words/ja.js";
import ko from "./words/ko.js";
import ru from "./words/ru.js";
export const language = { "zh-Hans": zhHans, "zh-Hant": zhHant, en, ja, ko, ru }[globalThis.PULSE_YEAR.language] ? globalThis.PULSE_YEAR.language : "en";
export const T = { "zh-Hans": zhHans, "zh-Hant": zhHant, en, ja, ko, ru }[language];
// Fonts, line breaks and the glyphs Chinese, Japanese and Korean share follow the page's language.
document.documentElement.lang = T.html;
/** The app's face, and the letter's, for every page and drawing. The system's own comes first; the second is for the script. The letter's ends with Windows' plain faces: its old serif ones are drawn in pixels. */
export const sans = `system-ui,-apple-system,${{ "zh-Hans": '"PingFang SC"', "zh-Hant": '"PingFang TC"', ja: '"Hiragino Sans"', ko: '"Apple SD Gothic Neo"' }[language] ?? "BlinkMacSystemFont"},sans-serif`;
export const serif = { "zh-Hans": '"Songti SC","Noto Serif SC","Microsoft YaHei",serif', "zh-Hant": '"Songti TC","Noto Serif TC","Microsoft JhengHei",serif', ja: '"Hiragino Mincho ProN","Noto Serif JP","Yu Mincho","Yu Gothic",serif', ko: '"AppleMyungjo","Noto Serif KR","Malgun Gothic",serif' }[language] ?? 'ui-serif,Georgia,serif';
document.documentElement.style.setProperty("--sans", sans); document.documentElement.style.setProperty("--serif", serif);
export const big = (v) => T.join(...T.figure(v)), count = T.group ?? group, money = T.money ?? ((v) => v < 10 ? `$${v.toFixed(2)}` : `$${group(v)}`);
export const pct = (v) => { const p = Math.round(v * 100); return p === 0 && v > 0 ? "<1%" : `${p}%`; };
/** A time as it is said, and as it stands on the page of the latest night, where the line under it says which half of the day. */
export const clock = T.clock ?? clock24, dial = T.dial ?? clock24;
export { group, trim, clamp };
