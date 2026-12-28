// The pictures of the year in review on the website: website.mjs. Two pages of the story and the last page with each egg the website names, in every language.
// Needs serve.py and browser.sh running, and cwebp. Writes to site/review/<language>/.
import { execFileSync } from "node:child_process"; import { mkdirSync, rmSync, writeFileSync } from "node:fs"; import { fileURLToPath } from "node:url";
const root = fileURLToPath(new URL("../../..", import.meta.url)), draft = `${root}build.noindex/year-recap/website/`, port = 9377, wait = (ms) => new Promise((r) => setTimeout(r, ms));
// The rainbow, the downgrade and the group photo are for the reader to find: they are not shown here.
const EGGS = { pixel: "cat,flat,2b6bff", glow: "ghost,fluffy", gold: "cat,fluffy" }, PAGES = { total: [1, 9.3], night: [5, 8.5] };
async function shoot(lang) {
  mkdirSync(draft, { recursive: true }); mkdirSync(`${root}site/review/${lang}`, { recursive: true });
  const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" })).json(), socket = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r) => socket.onopen = r);
  let id = 0; const waiting = new Map(); socket.onmessage = ({ data }) => { const m = JSON.parse(data); waiting.get(m.id)?.(m); }; const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); socket.send(JSON.stringify({ id, method, params })); });
  const run = async (expression) => { const { result } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description); return result.result.value; };
  const keep = (name, picture) => { const file = `${draft}${lang}-${name}.png`; writeFileSync(file, Buffer.from(picture.replace(/^data:.*?,/, ""), "base64")); execFileSync("cwebp", ["-quiet", "-q", "84", "-resize", "720", "0", file, "-o", `${root}site/review/${lang}/${name}.webp`]); rmSync(file); };
  await send("Emulation.setDeviceMetricsOverride", { width: 540, height: 960, deviceScaleFactor: 2, mobile: false });
  for (const [egg, robot] of Object.entries(EGGS)) {
    await send("Page.navigate", { url: `http://127.0.0.1:8123/b-posters/?lang=${lang}&bot=${egg},${robot}` }); await wait(2000);
    if (egg === "pixel") for (const [name, [page, t]] of Object.entries(PAGES)) { await run(`demo.seek(${page}, ${t}); new Promise((r) => setTimeout(r, 400))`); keep(name, await run(`document.getElementById("view").toDataURL("image/png")`)); }
    // Six seconds, for the robot to end its dance; then the picture that "Copy image" makes.
    await run(`globalThis.webkit = { messageHandlers: { yearRecap: { postMessage: async ({ picture }) => { globalThis.taken = picture; return true; } } } }; demo.seek(demo.last, 6); new Promise((r) => setTimeout(r, 6000))`);
    keep(egg, await run(`document.querySelector("[data-act=share]").click(); taken`));
  }
  socket.close(); await fetch(`http://127.0.0.1:${port}/json/close/${target.id}`); console.log(lang);
}
await Promise.all(["en", "zh-Hans", "zh-Hant", "ja", "ko", "ru"].map(shoot));
