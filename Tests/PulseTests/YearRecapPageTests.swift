import AppKit
import Foundation
import JavaScriptCore
import Testing
@testable import Pulse

/// The page the year in review is played from: what it may load, and how it is given its year.
@Suite("Year recap page")
struct YearRecapPageTests {
    private static let root = LocalizationSource.moduleBundle.resourceURL!.appending(path: "YearRecap")

    private static func text(_ path: String) throws -> String {
        try String(contentsOf: #require(YearRecapPage.file(at: path)), encoding: .utf8)
    }

    @Test("Every script, style and picture the page names is in the bundle")
    func complete() throws {
        var waiting = ["/posters/index.html"], seen: Set<String> = []
        let names = try Regex(#"(?:from|import|src=|href=)\s*\(?["']([^"'$:]+\.(?:js|css|png))["']"#)
        while let path = waiting.popLast() {
            guard seen.insert(path).inserted else { continue }
            let file = try #require(YearRecapPage.file(at: path), "\(path) is missing")
            guard ["html", "js", "css"].contains(file.pathExtension) else { continue }
            // A picture in the letter's drawings is found from the page, a module from the file that names it.
            for match in try String(contentsOf: file, encoding: .utf8).matches(of: names) {
                let name = String(match.output[1].substring!)
                let from = name.hasSuffix(".png") ? "/posters/index.html" : path
                waiting.append(URL(string: name, relativeTo: URL(string: "x://y" + from))!.path)
            }
        }
        #expect(seen.contains("/posters/posters.js") && seen.contains("/robots/fluffy.js") && seen.contains("/posters/letter/vinz.png"))
        #expect(seen.count > 20)
        for path in ["/robots/open-bot-avatar.js", "/robots/open-bot-avatars.json"] { #expect(YearRecapPage.file(at: path) != nil) }
    }

    /// WebKit leaves an animation that names only its start standing there when it is over: two windows of the letter
    /// stayed empty, and the last digit of the new year was missing. Chrome, where the pages are tried out, does not.
    @Test("An animation that names its start names its end")
    func ends() throws {
        let keyframes = try Regex(#"@keyframes ([\w-]+)\{((?:[^{}]*\{[^{}]*\})*)\}"#), start = try Regex(#"(?:^|[},])(?:from|0%)[{,]"#), end = try Regex(#"(?:^|[},])(?:to|100%)[{,]"#)
        var seen = 0
        for path in ["/shared/story.css", "/posters/letter/letter.css", "/posters/index.html"] {
            for match in try Self.text(path).matches(of: keyframes) {
                let name = match.output[1].substring!, steps = match.output[2].substring!
                seen += 1
                // The caret blinks out by leaving its last step to what is under it.
                guard name != "caret", steps.contains(start) else { continue }
                #expect(steps.contains(end), "\(name) in \(path)")
            }
        }
        #expect(seen > 20)
    }

    /// A night that ended after 7:03 left no two wrong answers to choose from, and the pages never started.
    @Test("Every latest night and every payback has three different answers to choose from")
    func questions() throws {
        let page = try #require(JSContext())
        let source = try Self.text("/posters/asks.js").replacing(try Regex(#"(?m)^import .*$"#), with: "").replacing("export ", with: "")
        let wrong = page.evaluateScript("""
        const trim = (v) => String(Math.round(v * 10) / 10), clock = String, T = { multiple: String };
        const made = new Function("late", "multiple", "trim", "clock", "T", \(String(decoding: try JSONEncoder().encode(source + "\ndeal(); return asks;"), as: UTF8.self)));
        const wrong = [];
        for (let k = 0; k <= 13 * 60; k++) for (const again of [0, 1, 2]) {
          const minute = 23 * 60 + k, times = 1.5 + k / 10, asks = made({ top: [{ minute }] }, times, trim, clock, T);
          const good = (ask, truth) => new Set(ask.options).size === 3 && ask.options[ask.right] === truth;
          if (!good(asks[5], String(minute)) || !good(asks[10], String(+trim(times)))) wrong.push(minute);
        }
        wrong.join()
        """)
        if let problem = page.exception { Issue.record("\(problem)") }
        #expect(wrong?.toString() == "")
    }

    @Test("Every mark a model or tool can have is served, as an outline")
    func marks() throws {
        for mark in RecapVendorMark.resources.union(SpendAgent.allCases.compactMap(\.iconResource)) {
            #expect(try Self.text("/marks/\(mark).svg").contains("<path"), "\(mark)")
        }
    }

    @Test("Nothing outside the page's files is served", arguments: [
        "/", "/posters", "/../Info.plist", "/posters/../../Localizable.strings", "/en.lproj/Localizable.strings",
        "/robots/claude.svg", "/marks/../YearRecap/posters/main.js", "/posters/.hidden",
    ])
    func refused(_ path: String) throws {
        if let file = YearRecapPage.file(at: path) {
            // A folder of the page itself has no contents to give.
            #expect((try? Data(contentsOf: file)) == nil, "\(path)")
        }
    }

    @Test("The policy lets the page load its own files only")
    func policy() {
        #expect(YearRecapPage.policy.hasPrefix("default-src 'none'") && !YearRecapPage.policy.contains("http") && !YearRecapPage.policy.contains("*"))
        #expect(YearRecapPage.opens(URL(string: "https://github.com/qunqin24/Pulse/issues/98")!))
        for link in ["file:///etc/hosts", "http://example.com", "x-apple.systempreferences:", "javascript:1"] { #expect(!YearRecapPage.opens(URL(string: link)!)) }
    }

    @Test("The pages speak the app's language, and English where they have no words of their own", arguments: [
        ("zh_Hans", "zh-Hans"), ("zh_CN", "zh-Hans"), ("zh_Hant", "zh-Hant"), ("zh_TW", "zh-Hant"), ("zh_HK", "zh-Hant"),
        ("en_US", "en"), ("ja_JP", "ja"), ("ko_KR", "ko"), ("ru_RU", "ru"), ("fr_FR", "en"),
    ])
    func language(_ locale: String, _ table: String) {
        #expect(YearRecapPage.language(for: Locale(identifier: locale)) == table)
    }

    /// The names in a word file, by their depth: every language has to answer the same questions.
    @Test("Every language has the same words as simplified Chinese", arguments: ["zh-Hant", "en", "ja", "ko", "ru"])
    func words(_ language: String) throws {
        let table = try #require(JSContext())
        /// Runs a word file with its imports taken off, and gives the shape of what it exports.
        func shape(_ path: String) throws -> String {
            let source = try Self.text(path).replacing(try Regex(#"(?m)^import .*$"#), with: "")
                .replacing("export default words;", with: "").replacing("export default {", with: "const words = {") + "\nwords;"
            let result = table.evaluateScript("""
            (() => { const year = 2026, trim = String, group = String, myriads = () => String, thousands = String, plural = (n, one) => one, clock24 = String;
            const words = eval(\(String(decoding: try JSONEncoder().encode(source), as: UTF8.self)));
            const shape = (v) => Array.isArray(v) ? v.length : v && typeof v === "object" ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, shape(v[k])])) : 0;
            const all = shape(words); for (const own of ["group", "money", "clock", "dial"]) delete all[own];
            return JSON.stringify(all); })()
            """)
            if let problem = table.exception { Issue.record("\(path): \(problem)"); table.exception = nil }
            return result?.toString() ?? ""
        }
        for folder in ["/shared/words/", "/posters/letter/words/"] {
            func keys(_ name: String) throws -> String {
                // How many words a headline is cut into is each language's own business; that it is there is not.
                try shape(folder + name + ".js").replacing(try Regex(#":[1-9]\d*"#), with: ":n")
            }
            let own = try keys(language)
            #expect(own.count > 200)
            #expect(try own == keys("zh-Hans"), "\(folder)\(language).js")
        }
    }

    @Test("It is offered from 1 December to 30 January, for the year that ends in between", arguments: [
        ("2026-11-30", nil), ("2026-12-01", 2026), ("2026-12-31", 2026), ("2027-01-01", 2026), ("2027-01-30", 2026), ("2027-01-31", nil), ("2027-07-01", nil),
    ] as [(String, Int?)])
    func season(_ day: String, _ year: Int?) throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "Asia/Shanghai"))
        for time in ["00:00:00", "23:59:59"] {
            let date = try Date("\(day)T\(time)+08:00", strategy: .iso8601)
            #expect(YearRecapPage.year(on: date, calendar: calendar) == year)
        }
    }

    @Test("The last page's picture goes on the clipboard as PNG and TIFF")
    @MainActor
    func copies() throws {
        let board = NSPasteboard(name: .init("YearRecapPageTests.\(UUID().uuidString)"))
        defer { board.releaseGlobally() }
        let bitmap = try #require(NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 9, pixelsHigh: 16, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
            isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
        ))
        let png = try #require(bitmap.representation(using: .png, properties: [:]))
        #expect(YearRecapWindowController.copy(png, to: board))
        #expect(board.data(forType: .png) == png && board.data(forType: .tiff) != nil)
        #expect(!YearRecapWindowController.copy(Data("not a picture".utf8), to: board))
        #expect(board.data(forType: .png) == png, "what was there stays when there is nothing to put in its place")
    }

    @Test("A name from the records reaches the page as text")
    func script() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let project = #"/w/a"; alert(1); "</script>"#
        let ledgers: [SpendAgent: UsageLedger] = [.claudeCode: AgentUsageLedger.build(
            [AgentUsageRecord(timestamp: Date(timeIntervalSince1970: 1_780_000_000), model: "m", tally: TokenTally(input: 5), sessionID: "s", project: project)],
            prices: [:], namespace: "t", calendar: calendar
        )]
        let recap = try #require(Recap.build(.year(2026), from: ledgers, prices: [:], now: Date(timeIntervalSince1970: 1_799_000_000), calendar: calendar))
        let script = try YearRecapPage.script(story: #require(YearStory.build(recap, from: ledgers)), language: "zh-Hans", kept: "a\"b")
        #expect(script.hasPrefix("globalThis.PULSE_YEAR = Object.assign({") && script.contains(#""kept":"a\"b""#))
        #expect(!script.contains(#"a"; alert"#))
    }

    @Test("The line for next year is kept by year, and an empty one is not")
    @MainActor
    func line() throws {
        let name = "YearRecapPageTests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let settings = AppSettings(defaults: defaults)
        #expect(settings.yearRecapLine(for: 2026) == nil)
        settings.keepYearRecapLine("  ", for: 2026)
        #expect(settings.yearRecapLine(for: 2026) == nil)
        settings.keepYearRecapLine(" 你好 ", for: 2026)
        #expect(settings.yearRecapLine(for: 2026) == "你好" && settings.yearRecapLine(for: 2027) == nil)
    }
}
