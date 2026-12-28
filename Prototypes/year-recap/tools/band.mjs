// Presses the parts of the band with a real mouse: each has to open its own page. Pictures in build.noindex/year-recap/band/.
import { mkdirSync, writeFileSync } from "node:fs";
const [path] = process.argv.slice(2), port = 9377;
const page = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" })).json(), ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => ws.onopen = r);
let id = 0, bad = 0; const wait = new Map(), errors = [], sleep = (ms) => new Promise((r) => setTimeout(r, ms));
ws.onmessage = ({ data }) => { const m = JSON.parse(data); if (m.id) { wait.get(m.id)(m); wait.delete(m.id); } if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text); };
const send = (method, params = {}) => new Promise((r) => { wait.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
const run = async (expression) => { const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); return r.result.exceptionDetails?.exception.description ?? r.result.result.value; };
const mouse = (type, x, y) => send("Input.dispatchMouseEvent", { type, x, y, button: type === "mouseMoved" ? "none" : "left", clickCount: 1 });
// The window's own size in the app: the page at half its size.
const press = async (x, y, ms = 40, to = x) => { await mouse("mouseMoved", x / 2, y / 2); await mouse("mousePressed", x / 2, y / 2); await sleep(ms); if (to !== x) await mouse("mouseMoved", to / 2, y / 2); await mouse("mouseReleased", to / 2, y / 2); };
const check = async (what, want, more = "true") => { const got = await run("demo.state.index"), ok = got === want && await run(more) === true; if (!ok) bad++; console.log(ok ? "  ok  " : "  BAD ", what.padEnd(44), "page", got + 1, "at", await run("+demo.state.t.toFixed(2)")); };
const dir = new URL("../../../build.noindex/year-recap/band/", import.meta.url).pathname; mkdirSync(dir, { recursive: true });
const shot = async (name) => writeFileSync(`${dir}${name}.png`, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64"));
await send("Runtime.enable"); await send("Page.enable"); await send("Network.enable"); await send("Network.setCacheDisabled", { cacheDisabled: true }); await send("Emulation.setDeviceMetricsOverride", { width: 540, height: 960, deviceScaleFactor: 1, mobile: false });
await send("Page.navigate", { url: `http://127.0.0.1:8123/${path.includes("/") ? path : path + "/"}` }); for (let i = 0; i < 100 && await run("!document.querySelector('#start.on')"); i++) await sleep(100); await sleep(300);
const parts = JSON.parse(await run("JSON.stringify([...document.querySelectorAll('#progress i')].map((e) => { const r = e.getBoundingClientRect(); return [r.left * 2, r.right * 2]; }))")), mid = (i) => (parts[i][0] + parts[i][1]) / 2, last = parts.length - 1;
await press(mid(4), 56); await sleep(200); await check("before the start it only begins", 0, "demo.state.playing");
for (const i of [...parts.keys()].reverse()) { await press(mid(i), 56); await sleep(120); await check(`part ${i + 1}`, i, "demo.state.playing && demo.state.t < 1"); }
await press(parts[6][0] + 1, 24); await sleep(80); await check("the edge of part 7", 6);
await press(mid(8), 88, 600); await sleep(80); await check("a long press on part 9", 8);
await press(mid(8), 56, 60, mid(2)); await sleep(80); await check("pressed on 9, let go on 3", 2);
await run("demo.seek(5, 3)"); await press(mid(9), 56); await sleep(300); await check("after a stop it plays on", 9, "demo.state.playing && demo.state.t > .1");
await run("demo.seek(5, .5); demo.play()"); await sleep(900); await check("a question is up", 5, "demo.state.asking"); await press(mid(1), 56); await sleep(80); await check("the band leaves a question", 1, "!demo.state.asking");
await press(500, 900); await sleep(80); await check("a tap below still turns", 2); await press(100, 900); await sleep(80); await check("and goes back", 1);
await run("demo.seek(2, 7); demo.play()"); await press(mid(9), 56); await sleep(130); await shot("coming-in"); await sleep(900); await shot("hover"); await run("demo.seek(3, 6)"); await mouse("mouseMoved", mid(7) / 2, 28); await sleep(300); await shot("light");
await run("demo.seek(demo.last, 7); demo.play()"); await press(mid(0), 56); await sleep(120); await check("from the last page to the first", 0);
console.log("  errors", errors.length ? errors.slice(0, 3) : "none", bad ? `, ${bad} BAD` : ""); ws.close(); await fetch(`http://127.0.0.1:${port}/json/close/${page.id}`); process.exitCode = bad || errors.length ? 1 : 0;
