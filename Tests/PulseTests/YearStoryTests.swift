import Foundation
import Testing
@testable import Pulse

/// The animated year in review's facts, from synthetic ledgers on a fixed clock and a UTC calendar.
@Suite("Year story")
struct YearStoryTests {
    private static let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        return calendar
    }()

    private static func at(_ month: Int, _ day: Int, _ hour: Int = 12, _ minute: Int = 0, year: Int = 2026) -> Date {
        calendar.date(from: DateComponents(year: year, month: month, day: day, hour: hour, minute: minute))!
    }

    private struct Work { let at: Date, tokens: Int; var model = "claude", session: String? = nil, project: String? = nil }

    private static let prices = ["claude": ModelPrice(input: 1, output: 1, cacheRead: 0.1, cacheWrite: 1, name: "Claude Opus"),
                                 "gpt": ModelPrice(input: 1, output: 1, cacheRead: 0.1, cacheWrite: 1, name: "GPT-6")]

    /// Through the builder the imported records use, so days, quarter-hours and sessions agree.
    private static func ledger(_ work: [Work]) -> UsageLedger {
        AgentUsageLedger.build(work.map {
            AgentUsageRecord(timestamp: $0.at, model: $0.model, tally: TokenTally(input: $0.tokens), sessionID: $0.session, project: $0.project)
        }, prices: prices, namespace: "test", calendar: calendar)
    }

    private static func story(_ ledgers: [SpendAgent: UsageLedger], now: Date = at(1, 3, year: 2027), paid: Double? = nil) throws -> YearStory? {
        let recap = try #require(Recap.build(.year(2026), from: ledgers, prices: prices, now: now, calendar: calendar))
        return YearStory.build(recap, from: ledgers, paid: paid, now: now)
    }

    @Test("A year without usage has no story")
    func empty() throws {
        #expect(try Self.story([:]) == nil)
        #expect(try Self.story([.claudeCode: Self.ledger([Work(at: Self.at(5, 5, year: 2025), tokens: 10)])]) == nil)
    }

    @Test("The letter's heavy days start when Pulse was published and carry their hours")
    func busiest() throws {
        let story = try #require(try Self.story([.claudeCode: Self.ledger([
            Work(at: Self.at(3, 1), tokens: 900), Work(at: Self.at(9, 24, 9), tokens: 100), Work(at: Self.at(9, 24, 22), tokens: 300),
            Work(at: Self.at(10, 2, 8), tokens: 500), Work(at: Self.at(8, 1), tokens: 700),
        ])]))
        #expect(story.busiest.map(\.at) == [274, 266])
        #expect(story.busiest[1].hours.count == 24 && story.busiest[1].hours[9] == 100 && story.busiest[1].hours[22] == 300)
        #expect(story.busiest[1].hours.reduce(0, +) == 400)
    }

    @Test("Days, months and shares agree with the recap's totals")
    func totals() throws {
        let claude = Self.ledger([
            Work(at: Self.at(1, 1), tokens: 100, session: "a", project: "/w/pulse"),
            Work(at: Self.at(3, 10), tokens: 300, session: "b", project: "/w/pulse"),
            Work(at: Self.at(3, 10), tokens: 50, model: "gpt", session: "c", project: "/w/site"),
        ])
        let codex = Self.ledger([Work(at: Self.at(3, 10, 15), tokens: 150, model: "gpt", session: "d", project: "/w/site")])
        let story = try #require(try Self.story([.claudeCode: claude, .codex: codex]))
        #expect(story.length == 365 && story.until == 365 && story.begin == 0)
        #expect(story.tokens == 600 && story.days.count == 365 && story.days.reduce(0, +) == 600)
        #expect(story.models.map(\.name) == ["Claude Opus", "GPT-6"])
        #expect(story.models[0].months[0] == 100 && story.models[0].months[2] == 300 && story.models[0].days == 2)
        #expect(story.models[1].tokens == 200 && story.models[1].days == 1)
        #expect(story.models.map(\.mark) == ["claude", "openai"])
        #expect(story.tools.map(\.tokens) == [450, 150] && story.tools[1].first == 68)
        #expect(story.together == 1)
        #expect(story.projects.map(\.name) == ["pulse", "site"] && story.projects.map(\.days) == [2, 1] && story.projects.map(\.sessions) == [2, 2])
        #expect(story.parts == .init(read: 0, write: 0, fresh: 600, output: 0))
    }

    @Test("A month's leader is found among every model, not only the year's five heaviest, and all are counted")
    func leaders() throws {
        // Seven models; the lightest of the year leads January, together with one of the five.
        var work = (1...6).map { Work(at: Self.at($0 + 5, 3), tokens: 1000 * $0, model: "m\($0)") }
        work += [Work(at: Self.at(1, 5), tokens: 900, model: "early"), Work(at: Self.at(1, 6), tokens: 10, model: "m6")]
        let story = try #require(try Self.story([.claudeCode: Self.ledger(work)]))
        #expect(story.models.count == YearStory.listed && !story.models.contains { $0.name == "early" })
        #expect(story.modelCount == 7 && story.leaders.count == 12)
        #expect(story.leaders[0] == .init(name: "early", mark: nil, tokens: 900))
        #expect(story.leaders[1] == nil)
        #expect(story.leaders[5]?.name == "m1" && story.leaders[10]?.name == "m6" && story.leaders[10]?.tokens == 6000)
    }

    @Test("An early day is not told as the latest night, nor is one that went on past noon")
    func early() throws {
        // Every two hours from one moment to another, in hours after midnight.
        func stretch(_ month: Int, _ day: Int, _ from: Double, _ to: Double) -> [Work] {
            stride(from: from, through: to, by: 2).map { Work(at: Self.at(month, day, 0).addingTimeInterval($0 * 3600), tokens: 5) }
        }
        let work = stretch(4, 2, 4.75, 16.75) + stretch(5, 2, 1.75, 15.75) + stretch(7, 2, 18.5, 24.5) + stretch(9, 1, 20, 38)
        let story = try #require(try Self.story([.claudeCode: Self.ledger(work)]))
        let late = try #require(story.late)
        // July 3 at 00:30; the one from September 1 ran on to 14:00 the next day.
        #expect(late.top[0].at == 183 && late.top[0].minute == 24 * 60 + 30)
        #expect(late.nights == 2)
    }

    @Test("The busiest day is described by its own work")
    func best() throws {
        let story = try #require(try Self.story([.claudeCode: Self.ledger([
            Work(at: Self.at(2, 2), tokens: 10, session: "a"),
            Work(at: Self.at(9, 24, 9), tokens: 200, model: "gpt", session: "b", project: "/w/site"),
            Work(at: Self.at(9, 24, 22), tokens: 600, session: "c", project: "/w/pulse"),
        ])]))
        #expect(story.best.at == 266 && story.best.tokens == 800 && story.best.sessions == 2)
        #expect(story.best.hour == 22 && story.best.model == "Claude Opus" && story.best.modelShare == 0.75 && story.best.project == "pulse")
        #expect(story.usualSessions == 2)
    }

    @Test("The latest night belongs to the evening it began, and is dated by the morning it ended")
    func late() throws {
        let story = try #require(try Self.story([.claudeCode: Self.ledger([
            Work(at: Self.at(4, 1, 14), tokens: 5, session: "day"),
            Work(at: Self.at(6, 17, 23), tokens: 20, session: "a"),
            Work(at: Self.at(6, 18, 1, 30), tokens: 30, session: "a"),
            Work(at: Self.at(6, 18, 4, 30), tokens: 40, session: "b"),
        ])]))
        let late = try #require(story.late)
        #expect(late.nights == 1)
        #expect(late.top[0] == .init(at: 168, minute: 28 * 60 + 30, from: 23 * 60, tokens: 90, sessions: 2))
        #expect(late.top[1].minute == 14 * 60)
    }

    @Test("A year still running ends today, and one that began midway says when")
    func running() throws {
        let story = try #require(try Self.story([.claudeCode: Self.ledger([
            Work(at: Self.at(6, 1), tokens: 10), Work(at: Self.at(12, 20), tokens: 10),
        ])], now: Self.at(12, 26)))
        #expect(story.until == 360 && story.days.count == 360 && story.begin == 151)
        #expect(story.before == nil)
    }

    @Test("Milestones are on days of their own, in order, and only what happened")
    func milestones() throws {
        var work = [Work(at: Self.at(1, 5), tokens: 400_000, session: "first", project: "/w/pulse")]
        for day in 1...120 { work.append(Work(at: Self.calendar.date(byAdding: .day, value: day, to: Self.at(1, 5))!, tokens: 100_000, session: "s\(day)")) }
        for day in 1...60 { work.append(Work(at: Self.calendar.date(byAdding: .day, value: day, to: Self.at(7, 1))!, tokens: 900_000, model: "gpt", session: "g\(day)")) }
        let story = try #require(try Self.story([.claudeCode: Self.ledger(work)]))
        let stops = story.milestones
        #expect(stops.count <= YearStory.mostMilestones && stops.map(\.at) == stops.map(\.at).sorted() && Set(stops.map(\.at)).count == stops.count)
        #expect(stops.first == .init(kind: .first, at: 4, name: "pulse"))
        #expect(stops.contains(.init(kind: .model, at: 182, name: "GPT-6", month: 6)))
        #expect(stops.contains { $0.kind == .sessions && $0.count == 100 })
        let largest = try #require(stops.last { $0.kind == .tokens })
        #expect(largest.count == 50_000_000)
        #expect(story.days[...largest.at].reduce(0, +) >= 50_000_000 && story.days[..<largest.at].reduce(0, +) < 50_000_000)
    }

    @Test("New Year's Eve comes from the lunar calendar, and only where it is a holiday")
    func holidays() {
        let eve = { (year: Int, language: String) in
            YearStory.holidays(year: year, calendar: Self.calendar, language: language).first { $0.name == .lunarNewYearsEve }?.at
        }
        #expect(eve(2026, "zh") == 46) // February 16
        #expect(eve(2027, "zh") == 35) // February 5
        #expect(eve(2026, "ko") == 46)
        #expect(eve(2026, "en") == nil)
        #expect(YearStory.holidays(year: 2028, calendar: Self.calendar, language: "en").map(\.at) == [0, 359])
    }

    /// One invented year both versions tell: core/parity/year-story.json holds its records and the story, and
    /// `core/crates/pulse-shell/src/recap/year_story_tests.rs` is held to the same file.
    /// `PULSE_PARITY=export` writes the stories again, after a rule changed.
    @Test("The Windows version tells the same story of the same year")
    func shared() throws {
        let file = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../../core/parity/year-story.json").standardizedFileURL
        let text = try String(contentsOf: file, encoding: .utf8)
        let sample = try #require(try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any])
        let prices = try JSONDecoder().decode([String: ModelPrice].self, from: JSONSerialization.data(withJSONObject: try #require(sample["prices"])))
        var records: [SpendAgent: [AgentUsageRecord]] = [:]
        for row in try #require(sample["records"] as? [[Any]]) {
            let time = try #require(row[0] as? String), agent = try #require((row[1] as? String).flatMap(SpendAgent.init(rawValue:)))
            func count(_ column: Int) -> Int { (row[column] as? Int) ?? 0 }
            records[agent, default: []].append(AgentUsageRecord(
                timestamp: try Date(time, strategy: .iso8601), model: try #require(row[2] as? String),
                tally: TokenTally(input: count(3), cacheWrite: count(6), cacheRead: count(5), output: count(4)),
                sessionID: row[7] as? String, project: row[8] as? String
            ))
        }
        var cases = try #require(sample["cases"] as? [[String: Any]])
        for (at, one) in cases.enumerated() {
            var calendar = Calendar(identifier: .gregorian)
            calendar.timeZone = try #require((one["zone"] as? String).flatMap(TimeZone.init(identifier:)))
            let now = try Date(try #require(one["now"] as? String), strategy: .iso8601)
            let ledgers = records.mapValues { AgentUsageLedger.build($0, prices: prices, namespace: "sample", calendar: calendar) }
            let recap = try #require(Recap.build(.year(2026), from: ledgers, prices: prices, now: now, calendar: calendar))
            let story = try #require(YearStory.build(recap, from: ledgers, paid: one["paid"] as? Double, now: now))
            var told = try #require(try JSONSerialization.jsonObject(with: JSONEncoder().encode(story)) as? [String: Any])
            // This depends on the language of the machine.
            told["holidays"] = (told["holidays"] as? [[String: Any]])?.filter { $0["name"] as? String != "lunarNewYearsEve" }
            if ProcessInfo.processInfo.environment["PULSE_PARITY"] == "export" { cases[at]["story"] = told; continue }
            let kept = try #require(one["story"] as? [String: Any])
            for key in Set(told.keys).union(kept.keys) { #expect((told[key] as? NSObject) == (kept[key] as? NSObject), "\(key)") }
        }
        guard ProcessInfo.processInfo.environment["PULSE_PARITY"] == "export" else { return }
        let head = try JSONSerialization.data(withJSONObject: cases, options: [.sortedKeys, .withoutEscapingSlashes])
        let start = try #require(text.range(of: "\"cases\": ")), end = try #require(text.range(of: ",\n\"records\""))
        try text.replacingCharacters(in: start.upperBound..<end.lowerBound, with: String(decoding: head, as: UTF8.self)).write(to: file, atomically: true, encoding: .utf8)
    }
}
