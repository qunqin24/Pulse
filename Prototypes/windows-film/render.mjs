// Looks at the film without playing it aloud. Needs build.py run first, and Prototypes/year-recap/tools/browser.sh running (hidden and muted).
//   node render.mjs sheet zh 0.5 3 …   a picture of each second, on one sheet
//   node render.mjs video zh           the whole film as MP4, 1920 × 1080 at 60 frames a second, with sound.m4a
//   node render.mjs cover zh           the cover, 4 : 3, 1920 × 1440
//   node render.mjs cover zh wide      the cover, 16 : 9, 1920 × 1080
//   node render.mjs cover zh tall      the cover for a phone, 3 : 4, 1242 × 1656
//   node render.mjs posters            the wide cover in six languages with the words of posters.json, into the Mac app's resources
import { execFileSync, spawn } from "node:child_process"; import { mkdirSync, renameSync, rmSync, writeFileSync } from "node:fs"; import { fileURLToPath } from "node:url";
const [kind, lang, ...times] = process.argv.slice(2), root = fileURLToPath(new URL("../..", import.meta.url)), out = `${root}build.noindex/windows-film/`, port = 9377;
const [wide, high] = (process.env.SIZE ?? (kind !== "cover" || times[0] === "wide" ? "1920x1080" : times[0] === "tall" ? "1242x1656" : "1920x1440")).split("x").map(Number);
async function open(name = `pulse-windows-${lang}`) {
  const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" })).json(), socket = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r) => socket.onopen = r);
  let id = 0, loaded; const waiting = new Map(), errors = [];
  socket.onmessage = ({ data }) => { const m = JSON.parse(data); if (m.method === "Page.loadEventFired") loaded?.(); if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text); waiting.get(m.id)?.(m); waiting.delete(m.id); };
  const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); socket.send(JSON.stringify({ id, method, params })); });
  const run = async (expression) => { const { result } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description); return result.result.value; };
  await send("Page.enable"); await send("Runtime.enable"); await send("Emulation.setDeviceMetricsOverride", { width: wide, height: high, deviceScaleFactor: 1, mobile: false });
  const ready = new Promise((r) => loaded = r); await send("Page.navigate", { url: `file://${out}${name}.html` }); await ready; if (errors.length) throw new Error(errors[0]);
  const shoot = async (t, format = "jpeg") => { await run(`film.still(${t})`); if (errors.length) throw new Error(errors[0]); return Buffer.from((await send("Page.captureScreenshot", { format, ...(format === "jpeg" ? { quality: 97 } : {}) })).result.data, "base64"); };
  return { run, shoot, close: async () => { socket.close(); await fetch(`http://127.0.0.1:${port}/json/close/${target.id}`); } };
}
if (kind === "posters") {
  for (const each of ["en", "zh-Hans", "zh-Hant", "ja", "ko", "ru"]) {
    const page = await open(`poster-${each}`), png = `${out}poster-${each}.png`; await page.run(`document.body.classList.add("cover", "wide")`);
    // The first line ends before the card, the second before the panel; smaller letters keep the lines where they are.
    await page.run(`(() => { const h = document.querySelector("#cover h1"), [a, b] = h.querySelectorAll("span"), size = parseFloat(getComputedStyle(h).fontSize); h.style.lineHeight = size * 1.12 + "px";
      for (let k = 1; k > .5 && (a.offsetWidth > 1130 || b.offsetWidth > 1600); k -= .02) h.style.fontSize = size * k + "px"; })()`);
    writeFileSync(png, await page.shoot(await page.run("film.LENGTH"), "png")); await page.close();
    const file = `${root}Sources/Pulse/Resources/windows-poster-${each}.webp`; execFileSync("cwebp", ["-quiet", "-q", "88", "-resize", "1200", "675", png, "-o", file]); console.log(file);
  }
} else if (kind === "cover") {
  const shape = times[0] ?? "", page = await open(); await page.run(`document.body.classList.add(${JSON.stringify(shape === "tall" ? "tall" : "cover")}${shape === "wide" ? ', "wide"' : ""})`);
  const file = `${out}cover-${lang}${shape && `-${shape}`}.png`; writeFileSync(file, await page.shoot(shape === "tall" ? Number(times[1] ?? 62.07) : await page.run("film.LENGTH"), "png")); await page.close(); console.log(file);
} else if (kind === "sheet") {
  const draft = `${out}sheet/`; rmSync(draft, { recursive: true, force: true }); mkdirSync(draft, { recursive: true }); const page = await open();
  for (const [i, t] of times.entries()) writeFileSync(`${draft}${String(i).padStart(3, "0")}.jpg`, await page.shoot(+t)); await page.close();
  const columns = +(process.env.COLUMNS_ ?? 3); execFileSync("ffmpeg", ["-v", "error", "-y", "-i", `${draft}%03d.jpg`, "-vf", `scale=${process.env.EACH ?? 640}:-1,tile=${columns}x${Math.ceil(times.length / columns)}:padding=8:color=red`, "-frames:v", "1", `${out}sheet.png`]); console.log(`${out}sheet.png`);
} else if (kind === "video") {
  const FPS = 60, HANDS = 4, first = await open(), length = await first.run("film.LENGTH"), sound = `${out}sound.m4a`; await first.close();
  const file = `${out}pulse-windows-${lang}.mp4`, draft = file.replace(".mp4", ".part.mp4"), encoder = spawn("ffmpeg", ["-v", "error", "-y", "-f", "image2pipe", "-framerate", FPS, "-c:v", "mjpeg", "-i", "-", "-i", sound, "-vf", "scale=in_color_matrix=bt601:in_range=pc:out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int+bicubic,format=yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-c:v", "libx264", "-preset", "slow", "-crf", "16", "-c:a", "copy", "-t", length, "-movflags", "+faststart", draft], { stdio: ["pipe", "inherit", "inherit"] });
  // Several pages draw a second each; a frame depends on its time alone.
  const total = length * FPS, STRETCH = 60, stretches = Array.from({ length: Math.ceil(total / STRETCH) }, () => { let done; const promise = new Promise((r) => done = r); return { promise, done }; }); let taken = 0;
  const hands = Array.from({ length: HANDS }, async () => { const page = await open(); for (let n; (n = taken++) < stretches.length;) { const frames = []; for (let i = n * STRETCH; i < Math.min((n + 1) * STRETCH, total); i++) frames.push(await page.shoot((i / FPS).toFixed(5))); stretches[n].done(frames); } await page.close(); });
  for (const [n, { promise }] of stretches.entries()) { for (const frame of await promise) if (!encoder.stdin.write(frame)) await new Promise((r) => encoder.stdin.once("drain", r)); stretches[n] = null; if (n % 10 === 0) console.log(`${n} / ${length} s`); }
  encoder.stdin.end(); await Promise.all(hands); await new Promise((r) => encoder.on("close", r)); renameSync(draft, file); console.log(file);
}
