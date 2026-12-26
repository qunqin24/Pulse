// How a figure is written, for the word tables of every language.
export const trim = (v, places) => String(+v.toFixed(places)), group = (v) => Math.round(v).toLocaleString("en-US");
/** 68亿, 5,100万, with the units of the language: 10⁴, 10⁸ and 10¹². */
export const myriads = (wan, yi, zhao) => (v) => v < 1e4 ? [group(v), ""] : v < 1e8 ? [v < 1e5 ? trim(v / 1e4, 1) : group(v / 1e4), wan] : v < 1e12 ? [v < 1e10 ? trim(v / 1e8, 1) : group(v / 1e8), yi] : [trim(v / 1e12, 1), zhao];
/** 6.8B, 51M. */
export const thousands = (v) => { for (const [size, unit] of [[1e12, "T"], [1e9, "B"], [1e6, "M"], [1e3, "K"]]) if (v >= size) return [v < size * 100 ? trim(v / size, 1) : group(v / size), unit]; return [group(v), ""]; };
/** The hour and the minute of a clock of 24 hours; a night goes on past 1440. */
export const clock24 = (minute) => `${Math.floor(minute / 60) % 24}:${String(minute % 60).padStart(2, "0")}`;
/** 1 and 21, 2 and 24, 5 and 11: the three forms a Russian count takes. */
export const plural = (n, one, few, many) => { const a = Math.round(n) % 100, b = a % 10; return a > 10 && a < 20 ? many : b === 1 ? one : b > 1 && b < 5 ? few : many; };
