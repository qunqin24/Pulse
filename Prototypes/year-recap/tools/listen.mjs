// Renders each page of a story's score without speakers: peak, and loudness for every second.
// node listen.mjs <folder> [--wav]: with --wav, each page is also written to build.noindex/year-recap/sound/<page>.wav.
import { mkdirSync, writeFileSync } from "node:fs";
const [path, wav] = process.argv.slice(2), port = 9377, dir = new URL("../../../build.noindex/year-recap/sound/", import.meta.url).pathname;
const page = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" })).json(), ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => ws.onopen = r);
let id = 0; const wait = new Map();
ws.onmessage = ({ data }) => { const m = JSON.parse(data); if (m.id) { wait.get(m.id)(m); wait.delete(m.id); } };
const send = (method, params = {}) => new Promise((r) => { wait.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
await send("Page.enable"); await send("Network.enable"); await send("Network.setCacheDisabled", { cacheDisabled: true }); await send("Page.navigate", { url: `http://127.0.0.1:8123/${path}/` }); await new Promise((r) => setTimeout(r, 2000));
const expression = `(async()=>{const {Band}=await import("/shared/sound.js"),{Score}=await import("/shared/story.js"),{cues,thick,bar,BPM}=await import("/${path.split("/")[0]}/score.js"),lines=[],waves=[];
for(let i=0;i<demo.times.length;i++){const T=demo.times[i],c=new OfflineAudioContext(2,RATE*(T+.2)|0,RATE),b=new Band(c),s=new Score({cues,thick,bar,bpm:BPM});s.turn(i,0);for(let t=0;t<T;t+=1/60)s.run(b,i,t,t+.05);const o=await c.startRendering(),l=o.getChannelData(0);let peak=0;const out=[];for(let q=0;q<Math.floor(T);q++){let e=0;for(let k=0;k<RATE;k++){const v=l[q*RATE+k];e+=v*v;peak=Math.max(peak,Math.abs(v))}out.push(Math.round(20*Math.log10(Math.sqrt(e/RATE)+1e-6)))}lines.push(i+"  cues "+cues[i].length+"  peak "+peak.toFixed(2)+"  dB "+out.join(" "));if(${!!wav}){const r=o.getChannelData(1),s=new Int16Array(l.length*2);for(let k=0;k<l.length;k++){s[k*2]=Math.max(-1,Math.min(1,l[k]))*32767;s[k*2+1]=Math.max(-1,Math.min(1,r[k]))*32767}const u=new Uint8Array(s.buffer);let x="";for(let k=0;k<u.length;k+=32768)x+=String.fromCharCode(...u.subarray(k,k+32768));waves.push(btoa(x))}}return{text:lines.join("\\n"),waves}})()`.replaceAll("RATE", wav ? "48000" : "24000");
const r = await send("Runtime.evaluate", { awaitPromise: true, returnByValue: true, expression });
const { text, waves } = r.result.result.value ?? {}; console.log(path); console.log(r.result.exceptionDetails?.exception.description ?? text);
if (waves?.length) { mkdirSync(dir, { recursive: true }); waves.forEach((x, i) => { const d = Buffer.from(x, "base64"), h = Buffer.alloc(44); h.write("RIFF", 0); h.writeUInt32LE(36 + d.length, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(2, 22); h.writeUInt32LE(48000, 24); h.writeUInt32LE(192000, 28); h.writeUInt16LE(4, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(d.length, 40); writeFileSync(`${dir}${i}.wav`, Buffer.concat([h, d])); }); console.log(dir); }
ws.close(); await fetch(`http://127.0.0.1:${port}/json/close/${page.id}`);
