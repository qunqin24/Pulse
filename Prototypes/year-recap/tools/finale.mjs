// The hidden ending as it really comes: waits on the last page, leaves again, and pictures it in build.noindex/year-recap/finale/.
import { mkdirSync, writeFileSync } from "node:fs";
const [path] = process.argv.slice(2), port = 9377;
const page = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" })).json(), ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => ws.onopen = r);
let id = 0; const wait = new Map(), errors = [];
ws.onmessage = ({ data }) => { const m = JSON.parse(data); if (m.id) { wait.get(m.id)(m); wait.delete(m.id); } if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text); if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") errors.push(JSON.stringify(m.params.args)); };
const send = (method, params = {}) => new Promise((r) => { wait.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
const run = async (expression) => { const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); return r.result.exceptionDetails?.exception.description ?? r.result.result.value; }, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const mouse = (type, x, y) => send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 }), click = async (x, y) => { await mouse("mousePressed", x, y); await sleep(40); await mouse("mouseReleased", x, y); };
const key = async (k, code) => { for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: k, code: k === " " ? "Space" : k, windowsVirtualKeyCode: code }); };
const state = async () => { const s = await run("JSON.stringify([demo.state.index, +demo.state.t.toFixed(1), demo.state.playing, window.ac?.state])"); return s; };
const say = async (what) => console.log(" ", what.padEnd(26), await state());
await send("Runtime.enable"); await send("Page.enable"); await send("Network.enable"); await send("Network.setCacheDisabled", { cacheDisabled: true }); await send("Emulation.setDeviceMetricsOverride", { width: 784, height: 983, deviceScaleFactor: 1, mobile: false });
await send("Page.addScriptToEvaluateOnNewDocument", { source: `const c=AudioNode.prototype.connect;AudioNode.prototype.connect=function(d,...a){if(d instanceof AudioDestinationNode){window.ac=this.context;window.an=this.context.createAnalyser();an.fftSize=32768;c.call(this,an)}return c.call(this,d,...a)};window.level=()=>{const f=new Float32Array(32768);an.getFloatTimeDomainData(f);let p=0;for(const v of f)p=Math.max(p,Math.abs(v));return p.toFixed(2)}` });
const dir = new URL("../../../build.noindex/year-recap/finale/", import.meta.url).pathname, K = 983 / 1920, X = (784 - 1080 * K) / 2; mkdirSync(dir, { recursive: true });
const at = (x, y) => [X + x * K, y * K], tap = (x, y) => click(...at(x, y)), get = (e) => run(`JSON.stringify(${e})`), said = async (what, e = "demo.state") => console.log(" ", what.padEnd(30), await get(e));
let n = 0; const shot = async () => { const { result } = await send("Page.captureScreenshot", { format: "png", clip: { x: X, y: 0, width: 1080 * K, height: 983, scale: 1 } }); writeFileSync(`${dir}${String(n++).padStart(4, "0")}.png`, Buffer.from(result.data, "base64")); };
await send("Page.navigate", { url: `http://127.0.0.1:8123/${path}` }); await sleep(2000); console.log(path); await click(392, 455); await sleep(300);await sleep(5400); await said("last page"); await tap(540, 520); await sleep(8600); await said("tap started the wait again"); await run("window.gaps = []; let was = 0; const look = (now) => { if (was && demo.state.index === demo.times.length - 1) gaps.push(now - was); was = now; requestAnimationFrame(look); }; requestAnimationFrame(look); 0");
while (JSON.parse(await get("demo.state.index - demo.last")) < 1) await sleep(30); const clock = Date.now(), until = async (s) => { await sleep(Math.max(0, clock + s * 1000 - Date.now())); await shot(); };
for (const s of [.05, .3, .5, .65, .8, .95, 1.15, 1.6, 1.9, 3.2, 4.8, 6.6, 7.3, 8.3, 9.4, 9.8, 10.4, 12]) await until(s); await said("photo"); await said("frames over 25 ms, of all", "[gaps.filter((x) => x > 25).length, gaps.length]"); await tap(540, 900); await sleep(300); await said("tap goes back"); await shot();
// It comes by itself once in a playing. Opening the letter, another page and the way back do not bring it again; a replay does.
const stays = async (what, want) => { const i = JSON.parse(await get("demo.state.index - demo.last")); await said(i === want ? what : `BAD ${what}`, "[demo.state.index, +demo.state.t.toFixed(1), demo.state.linger]"); if (i !== want) errors.push(what); };
await sleep(13000); await stays("left alone, it stays", 0); await shot();
await run("demo.seek(demo.last - 1, demo.times[demo.last - 1] - .3); demo.play()"); await sleep(18500); await stays("come back to, it stays", 0);
await run("document.querySelector('[data-act=replay]').click(); demo.seek(demo.last, 4.5); demo.play()"); await sleep(12000); await stays("after a replay it comes again", 1);
console.log("  errors", errors.length ? errors.slice(0, 3) : "none"); ws.close(); await fetch(`http://127.0.0.1:${port}/json/close/${page.id}`);
