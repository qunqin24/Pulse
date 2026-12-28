import AppKit
import Foundation
import SwiftUI
import Testing
import WebKit
@testable import Pulse

/// Plays the year in review in the system's WebKit from the bundle, as the window does, and pictures every page.
///
///     PULSE_YEAR_RECAP_PREVIEW=build.noindex/year-recap/webkit swift test --filter YearRecapRender
///
/// `PULSE_YEAR_RECAP_LANGUAGE=ja` plays it in another language.
///
/// The year is made up, and the page has no way to a speaker: nothing is heard.
@Suite("Year recap rendering", .serialized)
@MainActor
struct YearRecapRenderTests {
    private static let watch = """
    globalThis.PROBLEMS = []; const note = (s) => PROBLEMS.push(String(s));
    addEventListener("error", (e) => note("error " + (e.message || e.target?.src)), true);
    addEventListener("unhandledrejection", (e) => note("rejected " + e.reason));
    addEventListener("securitypolicyviolation", (e) => note("policy " + e.violatedDirective + " " + e.blockedURI));
    const join = AudioNode.prototype.connect; AudioNode.prototype.connect = function (to, ...rest) { return to instanceof AudioDestinationNode ? to : join.call(this, to, ...rest); };
    """

    /// Stands in for the window: keeps what the page asks to have saved.
    private final class Window: NSObject, WKScriptMessageHandlerWithReply {
        var picture: Data?, line: String?
        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) async -> (Any?, String?) {
            let body = message.body as? [String: Any]
            if let text = body?["picture"] as? String { picture = Data(base64Encoded: text) }
            if let text = body?["line"] as? String { line = text }
            return (true, nil)
        }
    }

    static func story() throws -> YearStory {
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = TimeZone(identifier: "UTC")!
        let made = try year(utc)
        let recap = try #require(Recap.build(.year(2026), from: made.loaded.ledgers, prices: made.loaded.prices, now: made.now, calendar: made.calendar))
        return try #require(YearStory.build(recap, from: made.loaded.ledgers, paid: 2400, now: made.now))
    }

    private static func year(_ calendar: Calendar) throws -> (loaded: RecapSource.Loaded, now: Date, calendar: Calendar) {
        let start = calendar.date(from: DateComponents(year: 2026, month: 1, day: 1))!
        let prices = ["claude-opus": ModelPrice(input: 5, output: 25, cacheRead: 0.5, cacheWrite: 6, name: "Claude Opus"),
                      "gpt": ModelPrice(input: 2, output: 10, cacheRead: 0.2, cacheWrite: 2, name: "GPT-5.6 Sol")]
        var records: [SpendAgent: [AgentUsageRecord]] = [:]
        for day in 0..<365 where day % 6 != 4 {
            for turn in 0..<(3 + day % 5) {
                let codex = (day / 40 + turn) % 3 == 1
                let weight = 40_000 * (1 + (day * 7 + turn * 3) % 11) * (day > 200 ? 2 : 1)
                records[codex ? .codex : .claudeCode, default: []].append(AgentUsageRecord(
                    timestamp: start.addingTimeInterval(Double(day) * 86400 + Double([9, 14, 20, 22, 23, 26, 21][turn % 7]) * 3600 + Double(day % 50) * 60),
                    model: codex ? "gpt" : "claude-opus", tally: TokenTally(input: weight, cacheWrite: weight, cacheRead: weight * 12, output: weight / 8),
                    sessionID: "s\(day)-\(turn)", project: "/work/\(["pulse", "agent-lab", "notes-site"][(day / 9 + turn) % 3])"
                ))
            }
        }
        let ledgers = records.mapValues { AgentUsageLedger.build($0, prices: prices, namespace: "render", calendar: calendar) }
        let now = calendar.date(from: DateComponents(year: 2027, month: 1, day: 3))!
        return (RecapSource.Loaded(ledgers: ledgers, prices: prices, earliest: start), now, calendar)
    }

    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"] != nil))
    func render() async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        _ = NSApplication.shared

        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.setURLSchemeHandler(YearRecapFiles(), forURLScheme: YearRecapPage.scheme)
        for source in [Self.watch, try YearRecapPage.script(story: Self.story(), language: ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_LANGUAGE"] ?? "zh-Hans", kept: nil)] {
            configuration.userContentController.addUserScript(WKUserScript(source: source, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
        let answer = Window()
        configuration.userContentController.addScriptMessageHandler(answer, contentWorld: .page, name: "yearRecap")
        let page = WKWebView(frame: NSRect(x: 0, y: 0, width: 540, height: 960), configuration: configuration)
        // Off screen, and still drawn as if it were seen.
        page.setValue(false, forKey: "windowOcclusionDetectionEnabled")
        let window = NSWindow(contentRect: NSRect(x: -3000, y: 0, width: 540, height: 960), styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = page
        window.orderBack(nil)
        defer { window.close() }
        page.load(URLRequest(url: YearRecapPage.start))

        for _ in 0..<100 where (try? await page.evaluateJavaScript("typeof demo")) as? String != "object" { try await Task.sleep(for: .milliseconds(100)) }
        let problems = try await page.evaluateJavaScript("PROBLEMS.join('\\n')") as? String
        #expect(problems == "")
        let pages = try #require(try await page.evaluateJavaScript("demo.times.length") as? Int)
        #expect(pages >= 12)
        for index in 0..<pages {
            let speed = try await page.callAsyncJavaScript("""
            demo.seek(i, .05); demo.play(); const gaps = []; let last = await new Promise(requestAnimationFrame); const from = last;
            while (last - from < 2500) { const now = await new Promise(requestAnimationFrame); gaps.push(now - last); last = now; }
            demo.seek(i, demo.times[i] - .6); await new Promise(requestAnimationFrame);
            return Math.round(gaps.length / 2.5) + " fps, slowest frame " + Math.round(Math.max(...gaps)) + " ms";
            """, arguments: ["i": index], contentWorld: .page)
            print("page \(index + 1):", speed ?? "–")
            try await Task.sleep(for: .milliseconds(150))
            let image = try await page.takeSnapshot(configuration: nil)
            let bitmap = try #require(image.tiffRepresentation.flatMap(NSBitmapImageRep.init(data:)))
            try #require(bitmap.representation(using: .png, properties: [:])).write(to: folder.appending(path: String(format: "%04d.png", index)))
        }

        // A press on each part of the band, where it is on the screen, opens its page.
        let reached = try await page.callAsyncJavaScript("""
        demo.seek(0, 2); const parts = [...document.querySelectorAll("#progress i")], list = [];
        for (const part of parts) {
          const r = part.getBoundingClientRect(), at = { bubbles: true, clientX: r.x + r.width / 2, clientY: r.y + r.height / 2 };
          for (const kind of ["pointerdown", "pointerup"]) document.elementFromPoint(at.clientX, at.clientY).dispatchEvent(new PointerEvent(kind, at));
          list.push(demo.state.index);
        }
        return list;
        """, contentWorld: .page) as? [Int]
        #expect(reached == Array(0..<(pages - 1)))

        // The last page as a picture, then the letter, with a line written for next year.
        _ = try await page.callAsyncJavaScript("demo.seek(demo.last, demo.times[demo.last] - .1); document.querySelector('[data-act=share]').click()", contentWorld: .page)
        for _ in 0..<30 where answer.picture == nil { try await Task.sleep(for: .milliseconds(100)) }
        let picture = try #require(answer.picture), size = try #require(NSBitmapImageRep(data: picture))
        #expect(size.pixelsWide == 1080 && size.pixelsHigh == 1920)
        try picture.write(to: folder.appending(path: "saved.png"))
        let written = try await page.callAsyncJavaScript("""
        demo.letter.open(); const pause = (ms) => new Promise((r) => setTimeout(r, ms)); await pause(600);
        for (let i = 0; i < 40 && !document.querySelector(".capsule textarea"); i++) { demo.letter.seek ? demo.letter.seek(i, 60) : 0; await pause(60); }
        const field = document.querySelector(".capsule textarea"); if (!field) return "no field";
        field.value = "明年见"; field.dispatchEvent(new Event("input")); field.form.requestSubmit(); return demo.letter.state.kept;
        """, contentWorld: .page) as? String
        #expect(written == "明年见")
        for _ in 0..<20 where answer.line == nil { try await Task.sleep(for: .milliseconds(100)) }
        #expect(answer.line == "明年见")
        #expect(try await page.evaluateJavaScript("PROBLEMS.join('\\n')") as? String == "")
    }

    /// A year of gaps: two months away, seven models, a second tool with one heavy month. No page may fail, a page that does
    /// takes no other with it, a letter closed in the middle of a turn stays closed, and the group photo is what its button copies.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"] != nil), arguments: [20, 36, 60, 200])
    func away(_ gap: Int) async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"])).appending(path: "away")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        _ = NSApplication.shared
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = TimeZone(identifier: "UTC")!
        let start = utc.date(from: DateComponents(year: 2026, month: 1, day: 1))!, now = utc.date(from: DateComponents(year: 2027, month: 1, day: 3))!
        func record(_ day: Int, _ model: String, _ tokens: Int, hour: Int = 14) -> AgentUsageRecord {
            AgentUsageRecord(timestamp: start.addingTimeInterval(Double(day) * 86400 + Double(hour) * 3600), model: model, tally: TokenTally(input: tokens), sessionID: "s\(day)", project: "/w/p\(day % 7)")
        }
        let claude = (0..<365).filter { $0 < 40 || $0 >= 40 + gap }.map { record($0, $0 < 31 ? "early" : "m\($0 % 6)", $0 < 31 ? 10_000 : 3_000_000) }
        let codex = (0..<30).filter { 243 + $0 >= 40 + gap }.map { record(243 + $0, "m1", 40_000_000, hour: 23) } + [record(5, "early", 1000)]
        let ledgers: [SpendAgent: UsageLedger] = [.claudeCode: AgentUsageLedger.build(claude, prices: [:], namespace: "a", calendar: utc), .codex: AgentUsageLedger.build(codex, prices: [:], namespace: "b", calendar: utc)]
        let recap = try #require(Recap.build(.year(2026), from: ledgers, prices: [:], now: now, calendar: utc))
        let story = try #require(YearStory.build(recap, from: ledgers, now: now))
        #expect(story.leaders[0]?.name == "early" && story.modelCount == 7)

        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.setURLSchemeHandler(YearRecapFiles(), forURLScheme: YearRecapPage.scheme)
        for source in [Self.watch, try YearRecapPage.script(story: story, language: "zh-Hans", kept: nil)] {
            configuration.userContentController.addUserScript(WKUserScript(source: source, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
        let answer = Window()
        configuration.userContentController.addScriptMessageHandler(answer, contentWorld: .page, name: "yearRecap")
        let page = WKWebView(frame: NSRect(x: 0, y: 0, width: 540, height: 960), configuration: configuration)
        page.setValue(false, forKey: "windowOcclusionDetectionEnabled")
        let window = NSWindow(contentRect: NSRect(x: -3000, y: 0, width: 540, height: 960), styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = page
        window.orderBack(nil)
        defer { window.close() }
        page.load(URLRequest(url: YearRecapPage.start))
        for _ in 0..<100 where (try? await page.evaluateJavaScript("typeof demo")) as? String != "object" { try await Task.sleep(for: .milliseconds(100)) }
        let pages = try #require(try await page.evaluateJavaScript("demo.times.length") as? Int)
        for index in 0..<(pages - 1) {
            _ = try await page.callAsyncJavaScript("for (let t = .05; t < demo.times[i]; t += .4) { demo.seek(i, t); await new Promise(requestAnimationFrame); } demo.seek(i, demo.times[i] - .3); await new Promise(requestAnimationFrame);", arguments: ["i": index], contentWorld: .page)
            let image = try await page.takeSnapshot(configuration: nil)
            let bitmap = try #require(image.tiffRepresentation.flatMap(NSBitmapImageRep.init(data:)))
            try #require(bitmap.representation(using: .png, properties: [:])).write(to: folder.appending(path: String(format: "%d-%04d.png", gap, index)))
        }
        #expect(try await page.evaluateJavaScript("PROBLEMS.slice(0, 3).join('\\n')") as? String == "")
        // On the way to the return, one click for each day that comes up and none without: a fixed seven were once
        // played over a week with two days in it.
        let clicks = try await page.callAsyncJavaScript("""
        const { SPECIAL, WAKES, CELLS } = await import("./special.js"), { cues } = await import("./score.js"), own = [1.94, 2.3, 3.2];
        const heard = cues[SPECIAL].map(([at]) => at).filter((at) => at > 0 && at < WAKES && !own.includes(at)).sort((a, b) => a - b), seen = CELLS.map((x) => x.at);
        return [CELLS.length > 14, heard.length === seen.length, heard.every((at, i) => Math.abs(at - seen[i]) < .06), CELLS.find((x) => x.empty).at < 1.3, seen.at(-1) < WAKES - .3].join();
        """, contentWorld: .page) as? String
        #expect(clicks == "true,true,true,true,true")
        guard gap == 60 else { return }

        // A page that throws, with a clip and a scale left open: the next one is drawn over the whole canvas all the same.
        let corner = try await page.callAsyncJavaScript("""
        const frame = () => new Promise(requestAnimationFrame), view = document.getElementById("view").getContext("2d"), pixel = () => [...view.getImageData(1070, 1910, 1, 1).data].join();
        demo.seek(demo.last, 6); await frame(); const before = pixel();
        demo.seek(3, 5); const { clip } = view; view.clip = function () { this.scale(.1, .1); throw new Error("on purpose"); }; await frame(); await frame(); view.clip = clip;
        demo.seek(demo.last, 6); await frame(); await frame(); const after = pixel(); PROBLEMS.length = 0; return before === after ? "" : before + " / " + after;
        """, contentWorld: .page) as? String
        #expect(corner == "")

        // Closed 90 ms into a turn: no sheet is laid behind the envelope, and it opens again.
        let letter = try await page.callAsyncJavaScript("""
        const pause = (ms) => new Promise((r) => setTimeout(r, ms)), { letter } = demo, press = (key) => dispatchEvent(new KeyboardEvent("keydown", { key })), sheet = () => document.querySelector("#letter .sheet").dataset.sheet, box = document.getElementById("letter");
        letter.open(2); await pause(300); const up = sheet(); press("ArrowLeft"); await pause(90); press("Escape"); await pause(900);
        const closed = !letter.state.open && sheet() === up && !box.querySelector(".away"); letter.open(); await pause(100); press("Enter"); await pause(1700);
        const again = letter.state.open && letter.state.at === 0 && box.classList.contains("open") && !!box.querySelector(".art").firstChild; press("ArrowRight"); press("ArrowRight"); await pause(600); const turns = letter.state.at === 1; press("Escape"); return [closed, again, turns].join();
        """, contentWorld: .page) as? String
        #expect(letter == "true,true,true")

        // The page number lay over the button that closes the letter and turned the sheet back instead. Typing is struck
        // while words appear, rests while a finger holds the sheet, and ends once all of them are shown.
        let typing = try await page.callAsyncJavaScript("""
        const pause = (ms) => new Promise((r) => setTimeout(r, ms)), { letter } = demo, sheet = document.querySelector("#letter .sheet"), shut = sheet.querySelector(".shut"), struck = () => letter.state.struck;
        const press = (kind) => sheet.dispatchEvent(new PointerEvent(kind, { bubbles: true })), covered = [];
        letter.open(1); await pause(1200); const began = struck() > 2; press("pointerdown"); await pause(100); const held = struck(); await pause(500); const rests = struck() === held; press("pointerup"); sheet.dispatchEvent(new MouseEvent("click", { bubbles: true })); await pause(500); const goesOn = struck() > held;
        sheet.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: 400, clientY: 700 })); const shown = struck(); await pause(500); const ends = letter.state.all && struck() === shown;
        for (let i = 0; i < 13; i++) { letter.seek(i, 20); const r = shut.getBoundingClientRect(); if ([.1, .5, .9].some((x) => document.elementFromPoint(r.x + r.width * x, r.y + r.height / 2) !== shut)) covered.push(i); }
        const sound = document.getElementById("sound"), s = sound.getBoundingClientRect(), reach = sound.contains(document.elementFromPoint(s.x + s.width / 2, s.y + s.height / 2)); shut.click(); return [began, rests, goesOn, ends, reach, !letter.state.open, covered.length].join();
        """, contentWorld: .page) as? String
        #expect(typing == "true,true,true,true,true,true,0")

        // The hidden ending's button copies the photo, not the last page.
        let photo = try await page.callAsyncJavaScript("""
        const frame = () => new Promise(requestAnimationFrame), end = demo.times.length - 1, view = document.getElementById("view"); for (const t of [8, 9.6, 11.8]) { demo.seek(end, t); for (let i = 0; i < 20; i++) await frame(); }
        const up = view.toDataURL("image/png"); document.querySelector('[data-act=share]').click(); return up.slice(up.indexOf(",") + 1);
        """, contentWorld: .page) as? String
        for _ in 0..<30 where answer.picture == nil { try await Task.sleep(for: .milliseconds(100)) }
        #expect(answer.picture != nil && answer.picture == photo.flatMap { Data(base64Encoded: $0) })
        try answer.picture?.write(to: folder.appending(path: "photo.png"))

        // The photo has a button that goes back to the last page.
        let back = try await page.callAsyncJavaScript("""
        const button = document.getElementById("back"), shown = button.classList.contains("on"); button.click(); await new Promise((r) => setTimeout(r, 300)); return [shown, demo.state.index === demo.last, button.classList.contains("on"), button.textContent.length > 2 && button.textContent.length < 24].join();
        """, contentWorld: .page) as? String
        #expect(back == "true,true,false,true")

        // An egg by the fifth showing at the latest; the first is as rare as the cards say, and gold and rainbow always are.
        let odds = try await page.callAsyncJavaScript("""
        const { draw, drawn, CHANCE, EGGS } = await import("./bot.js"), was = { ...drawn }, seen = {}, n = 200000; let run = 0, longest = 0, fresh = 0, first = 0;
        while (!drawn.egg) draw();
        for (let i = 0; i < n; i++) { const after = run; draw(); if (!after) { fresh++; if (drawn.egg) first++; } if (drawn.egg) { seen[drawn.egg] = (seen[drawn.egg] ?? 0) + 1; run = 0; } else longest = Math.max(longest, ++run); }
        Object.assign(drawn, was); const near = (value, wanted) => Math.abs(value - wanted) < wanted * .12;
        return [longest === CHANCE.length - 1, near(first / fresh, .2), near(seen.gold / n, EGGS.gold.odds), near(seen.rainbow / n, EGGS.rainbow.odds), seen.pixel / n > EGGS.pixel.odds].join();
        """, contentWorld: .page) as? String
        #expect(odds == "true,true,true,true,true")

        // Some eggs turn into a rarer one after their card has been read, and not before, and some rainbows fade: at the odds the new card shows.
        let turning = try await page.callAsyncJavaScript("""
        const { draw, drawn, settle, TURN, TURNS, FALL } = await import("./bot.js"), was = { ...drawn }, came = {}, went = {}; let rainbows = 0, faded = 0;
        for (let i = 0; i < 400000; i++) {
          draw(); const path = [drawn.first, ...drawn.turns], at = path.indexOf("rainbow"); if (path.includes("faded") && (at < 0 || path[at + 1] !== "faded" || path.length !== at + 2)) return path.join("-");
          if (at >= 0) { rainbows++; if (path.includes("faded")) faded++; } if (!drawn.first) continue;
          came[drawn.first] = (came[drawn.first] ?? 0) + 1; const to = path[1]; if (to && to !== "faded") { if (!(to in (TURNS[drawn.first] ?? {}))) return path.join("-"); went[drawn.first + to] = (went[drawn.first + to] ?? 0) + 1; }
        }
        if (Math.abs(faded / rainbows - FALL) > FALL * .12) return `faded ${faded / rainbows}`;
        for (const from in TURNS) for (const [to, odds] of Object.entries(TURNS[from])) if (Math.abs(went[from + to] / came[from] - odds) > odds * .15) return `${from} ${to} ${went[from + to] / came[from]}`;
        Object.assign(drawn, { egg: "pixel", first: "pixel", turns: ["rainbow", "faded"] }); const seen = []; for (const t of [0, TURN[0] - .01, TURN[0], TURN[1], Infinity, 5]) { settle(t); seen.push(drawn.egg); }
        const { index, t } = demo.state; for (const at of [5, ...TURN.flatMap((x) => [x - .3, x + .05, x + .4, x + .9])]) demo.seek(demo.last, at);
        demo.seek(index, t); Object.assign(drawn, was); return seen.join();
        """, contentWorld: .page) as? String
        #expect(turning == "pixel,pixel,rainbow,faded,faded,pixel")

        // One that has turned stays so under the group photo, with nothing drawn at a place that is no number; an old tap does not come back, and a picture is not taken in the middle of a change.
        let after = try await page.callAsyncJavaScript("""
        const { drawn, pokes, steady, settle, TURN } = await import("./bot.js"), was = { ...drawn }, state = demo.state, view = CanvasRenderingContext2D.prototype, whole = view.translate, odd = []; let bad = 0;
        const frame = async () => { for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame); }; view.translate = function (x, y) { if (!Number.isFinite(x + y)) bad++; return whole.call(this, x, y); };
        for (const [first, to] of [["pixel", "gold"], ["glow", "rainbow"], ["rainbow", "faded"]]) { Object.assign(drawn, { egg: first, first, turns: [to] }); demo.seek(demo.last, 9); pokes.push({ t: 8.5, now: performance.now() }); demo.seek(demo.last + 1, .5); await frame(); if (drawn.egg !== to) odd.push(`${to} ${drawn.egg}`); }
        demo.seek(demo.last, 9); const kept = pokes.length; demo.seek(demo.last, .1); await frame(); const gone = pokes.length; view.translate = whole;
        Object.assign(drawn, { first: "pixel", turns: ["rainbow", "faded"] }); const still = [5, 6, 6.3, 8, 9, 9.3].map((t) => { const at = steady(t); return [5, 8, 9].includes(t) && t !== 9 ? at === t : !TURN.some((x) => at > x - .94 && at < x + 1.59); }).every(Boolean);
        Object.assign(drawn, was); settle(0); demo.seek(state.index, state.t); return [bad, odd.join("; "), kept > 0, gone, still].join();
        """, contentWorld: .page) as? String
        #expect(after == "0,,true,0,true")

        // The hint on the button that plays it again: there when no egg was drawn, gone when one was, and it takes no click.
        let hint = try await page.callAsyncJavaScript("""
        const { drawn } = await import("./bot.js"), hint = document.querySelector("#actions .hint"), was = drawn.egg, frame = async () => { for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame); return hint.classList.contains("on"); };
        drawn.turns = []; demo.seek(demo.last, 8); drawn.egg = drawn.first = null; const without = await frame(); drawn.egg = drawn.first = "gold"; const with_ = await frame(); drawn.egg = drawn.first = null; demo.seek(demo.last + 1, 11.8); const photo = await frame(); drawn.egg = drawn.first = was; demo.seek(demo.last, 8); return [without, with_, photo, getComputedStyle(hint).pointerEvents].join();
        """, contentWorld: .page) as? String
        #expect(hint == "true,false,true,none")

        // The letter's day: the author's commits fall inside the reader's day, and the words say how many there were.
        let day = try await page.callAsyncJavaScript("""
        const { DAY, SHEETS } = await import("./letter/words.js"), say = SHEETS.find((x) => x.art === "day").say, n = DAY.commits.length;
        return [n > 0, DAY.commits.every((h) => h >= 0 && h < 24), DAY.shared === undefined || DAY.hours[DAY.shared] > 0 && DAY.commits.some((h) => Math.floor(h) === DAY.shared), n === 1 || say[1].includes(n), say.join("").includes("undefined")].join();
        """, contentWorld: .page) as? String
        #expect(day == "true,true,true,true,false")

        // The place of the right answer is not always the same.
        let places = try await page.callAsyncJavaScript("""
        const { asks, deal } = await import("./asks.js"), seen = new Set(); for (let i = 0; i < 200; i++) { deal(); if (new Set(asks[5].options).size !== 3) return "same twice"; seen.add(asks[5].right); } return [...seen].sort().join();
        """, contentWorld: .page) as? String
        #expect(places == "0,1,2")
        let problems = try await page.evaluateJavaScript("PROBLEMS.slice(0, 3).join('\\n')") as? String
        #expect(problems == "")
    }

    /// Every sheet of the letter played to its end in real time, all at once, and pictured there. Nothing that has
    /// finished arriving may still stand where it started, which is what `seek` cannot show.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"] != nil))
    func letter() async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"])).appending(path: "letter")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        _ = NSApplication.shared
        let sheets = (0..<13).map { index in Task { @MainActor in try await Self.sheet(index, in: folder) } }
        for (index, sheet) in sheets.enumerated() { let wrong = try await sheet.value; #expect(wrong == [], "sheet \(index + 1)") }
    }

    /// The same with a tap a second in, which shows the words at once and hurries the picture after them.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"] != nil))
    func hurried() async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"])).appending(path: "hurried")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        _ = NSApplication.shared
        let sheets = (0..<13).map { index in Task { @MainActor in try await Self.sheet(index, in: folder, tapped: true) } }
        for (index, sheet) in sheets.enumerated() { let wrong = try await sheet.value; #expect(wrong == [], "sheet \(index + 1)") }
    }

    private static let stuck = """
    [...document.querySelectorAll("#letter .sheet *")].flatMap((e, i) => e.getAnimations().filter((a) => a.playState === "finished").flatMap((a) => {
      const now = getComputedStyle(e), end = a.effect.getKeyframes().at(-1) ?? {};
      return end.opacity === "1" && now.opacity !== "1" || end.filter === "none" && /[1-9]\\.?\\d*px/.test(now.filter) || end.transform === "none" && !["none", "matrix(1, 0, 0, 1, 0, 0)"].includes(now.transform) ? [i + " " + a.animationName] : [];
    }))
    """

    /// The animations of the picture whose own time went back since the last look, by more than one that ends is set back to its end.
    private static let back = """
    (() => { const were = globalThis.WERE ?? new Map(), are = new Map(document.querySelector("#letter .art").getAnimations({ subtree: true }).map((a) => [a, a.currentTime])); globalThis.WERE = are;
      return [...are].filter(([a, t]) => t < were.get(a) - 200).map(([a, t]) => `${a.animationName} from ${were.get(a) | 0} back to ${t | 0}`); })()
    """

    /// What was found stuck twice running, so that a letter typed this very moment does not count.
    private static func sheet(_ index: Int, in folder: URL, tapped: Bool = false) async throws -> [String] {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.setURLSchemeHandler(YearRecapFiles(), forURLScheme: YearRecapPage.scheme)
        for source in [watch, try YearRecapPage.script(story: story(), language: ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_LANGUAGE"] ?? "zh-Hans", kept: nil)] {
            configuration.userContentController.addUserScript(WKUserScript(source: source, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
        let page = WKWebView(frame: NSRect(x: 0, y: 0, width: 540, height: 960), configuration: configuration)
        page.setValue(false, forKey: "windowOcclusionDetectionEnabled")
        let window = NSWindow(contentRect: NSRect(x: -3000, y: 0, width: 540, height: 960), styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = page
        window.orderBack(nil)
        defer { window.close() }
        page.load(URLRequest(url: YearRecapPage.start))
        for _ in 0..<200 where (try? await page.evaluateJavaScript("typeof demo")) as? String != "object" { try await Task.sleep(for: .milliseconds(100)) }
        _ = try await page.evaluateJavaScript("demo.seek(demo.last, 8); demo.letter.open(\(index)); 0")
        var before: Set<String> = [], found: Set<String> = [], picture: NSImage?
        for look in 0..<22 {
            try await Task.sleep(for: .milliseconds(600))
            // The ways out of the last two sheets are buttons, so a tap there only shows the words.
            if tapped, look == 1 { _ = try await page.evaluateJavaScript("document.querySelector('#letter .words').dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: 400, clientY: 700 })); 0") }
            guard try await page.evaluateJavaScript("demo.letter.state.at") as? Int == index else { break }
            let now = Set(try await page.evaluateJavaScript(stuck) as? [String] ?? ["no answer"])
            found.formUnion(now.intersection(before)); before = now
            found.formUnion(try await page.evaluateJavaScript(back) as? [String] ?? ["no answer"])
            let shot = try await page.takeSnapshot(configuration: nil)
            if try await page.evaluateJavaScript("demo.letter.state.at + document.querySelectorAll('#letter .away').length") as? Int == index { picture = shot }
        }
        let bitmap = try #require(picture?.tiffRepresentation.flatMap(NSBitmapImageRep.init(data:)))
        try #require(bitmap.representation(using: .png, properties: [:])).write(to: folder.appending(path: String(format: "%04d.png", index)))
        return found.sorted()
    }

    /// The window itself: opened, waiting for the records, playing and closed again; and the banner that opens it.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"] != nil))
    func window() async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_YEAR_RECAP_PREVIEW"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        _ = NSApplication.shared
        let name = "YearRecapRenderTests.\(UUID().uuidString)", defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let settings = AppSettings(defaults: defaults)
        settings.showsDockIconInSettings = false
        func picture(_ view: NSView, _ file: String) throws {
            let bitmap = try #require(view.bitmapImageRepForCachingDisplay(in: view.bounds))
            view.cacheDisplay(in: view.bounds, to: bitmap)
            try #require(bitmap.representation(using: .png, properties: [:])).write(to: folder.appending(path: file))
        }

        LocalizationSource.use(.chineseSimplified)
        defer { LocalizationSource.use(.system) }
        settings.readsTokenSpend = true
        let made = try Self.year(Recap.calendar)
        let model = RecapWindowModel(settings: settings, now: { made.now }, load: { _ in made.loaded })
        let controller = YearRecapWindowController(settings: settings, dock: DockPresence(settings: settings), model: model)
        controller.open(year: 2026)
        let waiting = try #require(NSApp.windows.first { $0.isVisible && $0.title == "年度回顾" })
        #expect(!(waiting.contentView is WKWebView), "it is on screen before the records have been read")
        for _ in 0..<100 where !(waiting.contentView is WKWebView) { try await Task.sleep(for: .milliseconds(100)) }
        #expect(waiting.contentView is WKWebView)
        #expect(model.recap?.tokens == nil, "the records are let go of once the page has its year")
        controller.open(year: 2026)
        #expect(NSApp.windows.count { $0.isVisible && $0.title == "年度回顾" } == 1)
        weak var page: WKWebView?
        do {
            let window = try #require(NSApp.windows.first { $0.contentView is WKWebView && $0.isVisible })
            #expect(window.title == "年度回顾")
            let shape = window.contentView!.frame.size
            #expect(abs(shape.width / shape.height - 9.0 / 16) < 0.01)
            page = window.contentView as? WKWebView
            for _ in 0..<60 where (try? await page?.evaluateJavaScript("typeof demo")) as? String != "object" { try await Task.sleep(for: .milliseconds(100)) }
            #expect(try await page?.evaluateJavaScript("typeof demo + ' ' + document.querySelector('#start button').textContent") as? String == "object 开始播放")
            window.close()
        }
        #expect(!NSApp.windows.contains { $0.contentView is WKWebView && $0.isVisible })
        #expect(page?.superview == nil)

        let view = NSHostingView(rootView: YearRecapBanner(year: 2026, play: {}, dismiss: {}).padding(24).frame(width: 680).background(.background))
        view.frame = NSRect(origin: .zero, size: view.fittingSize)
        view.layoutSubtreeIfNeeded()
        try await Task.sleep(for: .milliseconds(300))
        try picture(view, "banner.png")
    }
}
