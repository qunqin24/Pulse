// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The facts the animated year in review is drawn from, as the pages take them.
///
/// **Facts, never sentences.** Everything a page says is worded on the page
/// (`YearRecap/`), from what is here; what is not known is nil, and the page
/// that needs it leaves the figure out or is not shown. Totals are the year's
/// `Recap`, so the story and the recap cards cannot count one year two ways;
/// what is added here is what a `Recap` does not carry: each model's and tool's
/// months, the latest nights, what the busiest day was made of, and the days
/// something was reached. See Docs/recap.md.
///
/// A day is its index in the year, 0 for January 1.
struct YearStory: Encodable, Equatable, Sendable {
    /// A heavy day and the tokens of each of its hours.
    struct Busy: Encodable, Equatable, Sendable { let at: Int, hours: [Int] }
    /// Tokens of each kind. Nil on the story when they do not add up to the total.
    struct Parts: Encodable, Equatable, Sendable { let read, write, fresh, output: Int }
    /// The year before: how much, over how many days since its records begin, and how the average day compares (0.4 = +40%).
    struct Before: Encodable, Equatable, Sendable { let tokens, days: Int, change: Double }
    struct Best: Encodable, Equatable, Sendable {
        let at, tokens, sessions: Int
        /// The hour it was busiest in. Nil when a tool that took part records no time of day.
        let hour: Int?
        let cost: Double?
        let model: String?
        let modelShare: Double?
        let project: String?
    }
    struct Night: Encodable, Equatable, Sendable {
        /// The calendar day it ended on, and the minute after the midnight its evening began with (past 1440 the next morning).
        let at, minute: Int
        /// When it began, on the same clock.
        let from: Int
        let tokens, sessions: Int
    }
    struct Late: Encodable, Equatable, Sendable {
        /// Evenings that ran past midnight.
        let nights: Int
        /// The latest, latest first; four at most.
        let top: [Night]
    }
    struct Model: Encodable, Equatable, Sendable {
        let name: String
        let mark: String?
        let tokens, days: Int
        let months: [Int]
        let cost: Double?
    }
    struct Tool: Encodable, Equatable, Sendable {
        let name: String
        let mark: String?
        let tokens, days: Int
        let months: [Int]
        /// The first day it was used in the year.
        let first: Int
    }
    /// The model that did most of a month, and its tokens in that month.
    struct Leader: Encodable, Equatable, Sendable {
        let name: String
        let mark: String?
        let tokens: Int
    }
    struct Project: Encodable, Equatable, Sendable { let name: String, tokens, sessions, days: Int }
    /// A day something happened for the first time or was reached.
    struct Milestone: Encodable, Equatable, Sendable {
        enum Kind: String, Encodable, Sendable { case first, tokens, model, tool, sessions, longest }
        let kind: Kind
        let at: Int
        /// The model or tool; the project a first or largest session was in.
        var name: String? = nil
        /// The tokens or the session count reached, or the largest session's tokens.
        var count: Int? = nil
        /// `model`: the first month (0–11) it led.
        var month: Int? = nil
    }
    struct Holiday: Encodable, Equatable, Sendable {
        enum Name: String, Encodable, Sendable { case lunarNewYearsEve, newYearsDay, christmas }
        let name: Name
        let at: Int
    }

    let year: Int
    /// Days in the year, and the days of it this story covers: fewer while it runs.
    let length, until: Int
    /// The day this Mac's records begin, 0 when they are older than the year.
    let begin: Int
    let tokens: Int
    let days: [Int]
    let before: Before?
    let parts: Parts?
    let sessions: Int
    /// Sessions on an ordinary active day.
    let usualSessions: Int?
    let streak: Int
    let best: Best
    /// The heaviest days since Pulse was published, heaviest first and at most ten, for the letter's day: the author is on one of them too.
    let busiest: [Busy]
    let hours: [Int]?
    let persona: String?
    let late: Late?
    /// The heaviest, at most `listed`.
    let models: [Model]
    /// Every model of the year.
    let modelCount: Int
    /// The leader of each of the twelve months, **out of every model**: one that led a month need not be among the
    /// year's heaviest. Nil for a month without use.
    let leaders: [Leader?]
    let tools: [Tool]
    /// Days on which two tools or more were used.
    let together: Int
    let projects: [Project]
    /// Every project of the year, and the tokens that belong to one.
    let projectCount, projectTokens: Int
    let cost: Double?
    /// Whether the money is a floor: some of the work has no price.
    let costIsPartial: Bool
    let saved: Double?
    let cacheHit: Double?
    /// What the subscription cost over the same days. Nil when no price was typed.
    let paid: Double?
    let milestones: [Milestone]
    let holidays: [Holiday]
}

extension YearStory {
    static let listed = 5
    static let mostMilestones = 7

    /// Nil for a year with no usage.
    static func build(
        _ recap: Recap,
        from ledgers: [SpendAgent: UsageLedger],
        paid: Double? = nil,
        now: Date = Date()
    ) -> YearStory? {
        guard case .year(let year) = recap.period, !recap.isEmpty, let best = recap.busiestDay,
              let bounds = recap.period.bounds(calendar: recap.calendar) else { return nil }
        let calendar = recap.calendar
        let start = recap.start, end = recap.end
        /// A date's place in the year. Counted in calendar days: a day the clocks change on is still one.
        func index(_ date: Date) -> Int { calendar.dateComponents([.day], from: start, to: calendar.startOfDay(for: date)).day ?? 0 }
        func month(_ date: Date) -> Int { calendar.component(.month, from: date) - 1 }
        let inYear: (Date) -> Bool = { $0 >= start && $0 < end }

        // The ledgers the year is made of, as the summary counts them.
        let sources = ledgers.filter { agent, ledger in
            ledger.origin.supportsTokenSpend && recap.agents.contains { $0.agent == agent }
        }
        let summary = SpendSummary.of(sources, from: start, until: end, now: now, calendar: calendar)

        // Models, by the name they are shown under.
        var modelMonths: [String: [Int]] = [:]
        var modelDays: [String: Set<Int>] = [:]
        var tallies = TokenTally()
        for ledger in sources.values {
            for day in ledger.days where inYear(day.date) && day.tokens > 0 {
                tallies = tallies + day.tally
                for (raw, tokens) in day.models where tokens > 0 {
                    let name = ledger.modelNames[raw] ?? raw
                    let slot = month(day.date)
                    let sum = addingTokens(modelMonths[name]?[slot] ?? 0, tokens)
                    modelMonths[name, default: Array(repeating: 0, count: 12)][slot] = sum
                    modelDays[name, default: []].insert(index(day.date))
                }
            }
        }
        let models = recap.models.map { model in
            Model(
                name: model.name, mark: RecapVendorMark.resource(forModel: model.name), tokens: model.tokens,
                days: modelDays[model.name]?.count ?? 0, months: modelMonths[model.name] ?? Array(repeating: 0, count: 12),
                cost: model.cost
            )
        }

        // The heavier of the year where two did the same: `models` is in that order.
        let leaders = (0..<12).map { month -> Leader? in
            let most = models.map { $0.months[month] }.max() ?? 0
            return most == 0 ? nil : models.first { $0.months[month] == most }.map { Leader(name: $0.name, mark: $0.mark, tokens: most) }
        }

        let tools = recap.agents.map { row -> Tool in
            var months = Array(repeating: 0, count: 12)
            for day in sources[row.agent]?.days ?? [] where inYear(day.date) {
                months[month(day.date)] = addingTokens(months[month(day.date)], day.tokens)
            }
            return Tool(
                name: row.agent.displayName, mark: row.agent.iconResource, tokens: row.tokens, days: row.activeDays,
                months: months, first: row.activeDates.min().map(index) ?? 0
            )
        }
        var toolsByDay: [Date: Int] = [:]
        for row in recap.agents { for date in row.activeDates { toolsByDay[date, default: 0] += 1 } }

        // Sessions and projects by the days they have work on.
        var sessionsByDay: [Int: Int] = [:]
        var projectDays: [SpendSummary.Project.ID: Set<Int>] = [:]
        for row in summary.sessions {
            let worked = Self.days(of: row.session, calendar: calendar).filter(inYear).map(index)
            for day in Set(worked) { sessionsByDay[day, default: 0] += 1 }
            if let project = row.session.project { projectDays[.init(project, agent: row.agent), default: []].formUnion(worked) }
        }
        let used = summary.projects.filter { $0.tokens > 0 }
        let names = Dictionary(uniqueKeysWithValues: used.map { ($0.id, $0.name) })
        let counts = recap.days.enumerated().filter { $0.element.tokens > 0 }.compactMap { sessionsByDay[$0.offset] }.sorted()

        // The busiest day, summed up on its own by the same rules.
        let bestNext = calendar.date(byAdding: .day, value: 1, to: best.date) ?? end
        let bestDay = SpendSummary.of(sources, from: best.date, until: bestNext, now: now, calendar: calendar)
        let bestModel = bestDay.models.first
        let bestHour = bestDay.hasAggregateTiming ? nil : bestDay.hours.max { ($0.value, $1.key) < ($1.value, $0.key) }?.key

        let since = calendar.startOfDay(for: FirstOpening.published)
        let busiest = recap.days.filter { $0.tokens > 0 && $0.date >= since }
            .sorted { ($0.tokens, $1.date) > ($1.tokens, $0.date) }.prefix(10)
            .compactMap { day -> Busy? in
                let next = calendar.date(byAdding: .day, value: 1, to: day.date) ?? end
                let one = SpendSummary.of(sources, from: day.date, until: next, now: now, calendar: calendar)
                return one.hasAggregateTiming ? nil : Busy(at: index(day.date), hours: (0..<24).map { one.hours[$0] ?? 0 })
            }

        let kinds = tallies.checkedTotal == recap.tokens
            ? Parts(read: tallies.cacheRead, write: tallies.cacheWrite, fresh: tallies.input, output: tallies.output) : nil

        return YearStory(
            year: year,
            length: calendar.dateComponents([.day], from: bounds.start, to: bounds.end).day ?? 365,
            until: recap.elapsedDays,
            begin: recap.recordsBegin.map(index) ?? 0,
            tokens: recap.tokens,
            days: recap.days.map(\.tokens),
            before: Self.before(recap),
            parts: kinds,
            sessions: recap.sessions,
            usualSessions: counts.isEmpty ? nil : counts[counts.count / 2],
            streak: recap.longestStreak,
            best: Best(
                at: index(best.date), tokens: best.tokens, sessions: bestDay.sessions.count, hour: bestHour, cost: best.cost,
                model: bestModel?.name, modelShare: bestModel?.share,
                project: bestDay.projects.first { $0.tokens > 0 }.flatMap { names[$0.id] }
            ),
            busiest: busiest,
            hours: recap.hours,
            persona: recap.persona?.rawValue,
            late: Self.late(recap, sources: sources, sessions: summary.sessions, index: index),
            models: Array(models.prefix(listed)),
            modelCount: models.count,
            leaders: leaders,
            tools: tools,
            together: toolsByDay.values.count { $0 > 1 },
            projects: used.prefix(listed).map { project in
                Project(
                    name: names[project.id] ?? project.name, tokens: project.tokens, sessions: project.sessions,
                    days: projectDays[project.id]?.count ?? 0
                )
            },
            projectCount: used.count,
            projectTokens: used.reduce(0) { addingTokens($0, $1.tokens) },
            cost: recap.cost,
            costIsPartial: recap.unpricedTokens > 0,
            saved: recap.cacheSavings,
            cacheHit: recap.cacheHitRate,
            paid: paid,
            milestones: Self.milestones(
                recap, models: models, firstDays: modelDays.compactMapValues { $0.min() }, tools: tools, sessions: summary.sessions.map { ($0.agent, $0.session) },
                names: names, index: index
            ),
            holidays: Self.holidays(year: year, calendar: calendar).filter { $0.at < recap.days.count && recap.days[$0.at].tokens > 0 }
        )
    }

    /// The days a session has work on: its quarter-hours', else the days its records name.
    private static func days(of session: UsageLedger.Session, calendar: Calendar) -> [Date] {
        session.slots.isEmpty
            ? session.days.filter { $0.tokens > 0 }.map(\.date)
            : session.slots.filter { $0.tokens > 0 }.map { calendar.startOfDay(for: $0.start) }
    }

    /// Averages of the days, as `RecapCopy.change` weighs them, so a year that started in June is not half a year.
    private static func before(_ recap: Recap) -> Before? {
        guard let tokens = recap.previousTokens, let days = recap.previousDays, tokens > 0, days > 0, recap.observedDays > 0 else { return nil }
        let average = Double(tokens) / Double(days)
        return Before(tokens: tokens, days: days, change: Double(recap.tokens) / Double(recap.observedDays) / average - 1)
    }

    private static func late(
        _ recap: Recap, sources: [SpendAgent: UsageLedger], sessions: [SpendSummary.Session], index: (Date) -> Int
    ) -> Late? {
        guard recap.hours != nil else { return nil }
        let instants = sources.values.flatMap { Recap.instants(of: $0, from: recap.start, until: recap.end) }
        // One that went on past noon is not told as a night, whenever it began.
        let latest = Recap.stretches(instants, calendar: recap.calendar).filter { $0.workday.endMinute < 36 * 60 }.sorted { $0.workday.endMinute > $1.workday.endMinute }.prefix(4)
        guard !latest.isEmpty else { return nil }
        let quarter: TimeInterval = 15 * 60
        return Late(nights: recap.lateNights, top: latest.map { stretch in
            let inside: (UsageLedger.Slot) -> Bool = {
                $0.tokens > 0 && $0.start.addingTimeInterval(quarter) > stretch.first && $0.start <= stretch.last
            }
            return Night(
                at: index(stretch.last), minute: stretch.workday.endMinute,
                from: stretch.workday.endMinute - Int(stretch.last.timeIntervalSince(stretch.first) / 60),
                tokens: sources.values.filter { !$0.hasAggregateTiming }.flatMap(\.slots).filter(inside).reduce(0) { addingTokens($0, $1.tokens) },
                sessions: sessions.count { $0.session.slots.contains(where: inside) }
            )
        })
    }

    /// Round amounts a year can pass: 1, 2 and 5 of each power of ten.
    private static func rounds(upTo limit: Int, from least: Int) -> [Int] {
        var result: [Int] = [], power = least
        while power <= limit, power < Int.max / 10 {
            result += [1, 2, 5].map { $0 * power }.filter { $0 <= limit }
            power *= 10
        }
        return result
    }

    private static func milestones(
        _ recap: Recap, models: [Model], firstDays: [String: Int], tools: [Tool], sessions: [(agent: SpendAgent, session: UsageLedger.Session)],
        names: [SpendSummary.Project.ID: String], index: (Date) -> Int
    ) -> [Milestone] {
        guard let first = recap.days.firstIndex(where: { $0.tokens > 0 }) else { return [] }
        func project(_ row: (agent: SpendAgent, session: UsageLedger.Session)) -> String? {
            row.session.project.flatMap { names[.init($0, agent: row.agent)] }
        }
        var running: [Int] = []
        for day in recap.days { running.append(addingTokens(running.last ?? 0, day.tokens)) }
        func reached(_ goal: Int) -> Int? { running.firstIndex { $0 >= goal } }

        let started = sessions.filter { $0.session.start >= recap.start && $0.session.start < recap.end }.sorted { $0.session.start < $1.session.start }
        // Candidates in order of what a year is remembered by; the first seven on days of their own are kept.
        var wanted = [Milestone(kind: .first, at: first, name: started.first.flatMap { index($0.session.start) == first ? project($0) : nil })]
        let goals = rounds(upTo: recap.tokens, from: 1_000_000).suffix(9).reversed()
        func amount(_ goal: Int) -> Milestone? {
            reached(goal).map { at in Milestone(kind: .tokens, at: at, count: goal) }
        }
        if let largest = goals.first, let last = amount(largest) { wanted.append(last) }
        // A leader that was not there from the start. The first weeks of the records say nothing about when anything began.
        let settled = first + 14
        for model in models.prefix(3) {
            let leads = (0..<12).first { month in model.months[month] > 0 && models.allSatisfy { $0.months[month] <= model.months[month] } }
            if let leads, let day = firstDays[model.name], day >= settled { wanted.append(Milestone(kind: .model, at: day, name: model.name, month: leads)) }
        }
        for tool in tools.prefix(3) where tool.first >= settled { wanted.append(Milestone(kind: .tool, at: tool.first, name: tool.name)) }
        if let largest = sessions.max(by: { $0.session.tokens < $1.session.tokens }), let at = days(of: largest.session, calendar: recap.calendar).filter({ $0 >= recap.start && $0 < recap.end }).max() {
            wanted.append(Milestone(kind: .longest, at: index(at), name: project(largest), count: largest.session.tokens))
        }
        if let count = rounds(upTo: started.count, from: 100).last { wanted.append(Milestone(kind: .sessions, at: index(started[count - 1].session.start), count: count)) }
        wanted += goals.dropFirst().compactMap(amount)

        var taken: Set<Int> = [], kept: [Milestone] = []
        for stop in wanted where kept.count < mostMilestones && taken.insert(stop.at).inserted { kept.append(stop) }
        return kept.sorted { $0.at < $1.at }
    }

    /// The holidays of the year whose use the story can point out. New Year's Eve of the lunar calendar is the day before
    /// its first day, which `Calendar` knows. **Only where it is a holiday**: the reader's language decides, as it does the story's words.
    static func holidays(year: Int, calendar: Calendar, language: String? = LocalizationSource.locale.language.languageCode?.identifier) -> [Holiday] {
        guard let start = calendar.date(from: DateComponents(year: year, month: 1, day: 1)) else { return [] }
        func at(_ date: Date) -> Int { calendar.dateComponents([.day], from: start, to: calendar.startOfDay(for: date)).day ?? 0 }
        var result: [Holiday] = []
        var lunar = Calendar(identifier: .chinese)
        lunar.timeZone = calendar.timeZone
        if ["zh", "ko"].contains(language) {
            for offset in 0..<80 {
                guard let day = calendar.date(byAdding: .day, value: offset, to: start) else { break }
                let next = lunar.dateComponents([.month, .day], from: day)
                if next.month == 1, next.day == 1, next.isLeapMonth != true { result.append(Holiday(name: .lunarNewYearsEve, at: offset - 1)); break }
            }
        }
        result.append(Holiday(name: .newYearsDay, at: 0))
        if let christmas = calendar.date(from: DateComponents(year: year, month: 12, day: 25)) { result.append(Holiday(name: .christmas, at: at(christmas))) }
        return result
    }
}
