// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

extension Recap.Period {
    /// The calendar days the period covers: its first local midnight and the
    /// midnight that ends it (exclusive). Nil for a month outside 1...12, or a
    /// day that is not on the calendar (February 30), which names no span.
    ///
    /// **Days are counted, not hours.** A day ends at the next day's start and
    /// a week seven days on (`byAdding: .day`), so the day the clocks change
    /// is 23 or 25 hours long and a week across it is still seven days. Where
    /// a zone changes its clocks at midnight the day starts at the first
    /// instant it has (01:00), which `startOfDay` finds.
    func bounds(calendar: Calendar) -> (start: Date, end: Date)? {
        switch self {
        case .day(let year, let month, let day), .week(let year, let month, let day):
            guard let date = Self.civilDate(year: year, month: month, day: day, calendar: calendar) else { return nil }
            let start = calendar.startOfDay(for: date)
            let length = kind == .week ? 7 : 1
            guard let end = calendar.date(byAdding: .day, value: length, to: start) else { return nil }
            return (start, calendar.startOfDay(for: end))
        case .month(let year, let month):
            guard (1...12).contains(month),
                  let start = calendar.date(from: DateComponents(year: year, month: month, day: 1)),
                  let end = calendar.date(byAdding: .month, value: 1, to: start) else { return nil }
            return (start, end)
        case .year(let year):
            guard let start = calendar.date(from: DateComponents(year: year, month: 1, day: 1)),
                  let end = calendar.date(byAdding: .year, value: 1, to: start) else { return nil }
            return (start, end)
        }
    }

    /// The period before this one: the day before, the seven days before, the
    /// month before (December of the year before, from January), or the year
    /// before.
    var previous: Recap.Period {
        switch self {
        case .day(let year, let month, let day):
            Self.shifted(year: year, month: month, day: day, by: -1).map { .day(year: $0.year, month: $0.month, day: $0.day) } ?? self
        case .week(let year, let month, let day):
            Self.shifted(year: year, month: month, day: day, by: -7).map { .week(year: $0.year, month: $0.month, day: $0.day) } ?? self
        case .month(let year, let month):
            month > 1 ? .month(year: year, month: month - 1) : .month(year: year - 1, month: 12)
        case .year(let year):
            .year(year - 1)
        }
    }

    /// The midday of a calendar date, or nil when the date is not on the
    /// calendar: `DateComponents` would roll February 30 over to March 2.
    /// Midday, so a zone that skips midnight still has the instant.
    static func civilDate(year: Int, month: Int, day: Int, calendar: Calendar) -> Date? {
        guard (1...12).contains(month), day >= 1,
              let date = calendar.date(from: DateComponents(year: year, month: month, day: day, hour: 12)) else { return nil }
        let parts = calendar.dateComponents([.year, .month, .day], from: date)
        guard parts.year == year, parts.month == month, parts.day == day else { return nil }
        return date
    }

    /// A calendar date moved by whole days, worked out on dates alone (in
    /// UTC, where every day is 24 hours), so no zone's clock change can move it.
    static func shifted(year: Int, month: Int, day: Int, by days: Int) -> (year: Int, month: Int, day: Int)? {
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = TimeZone(identifier: "UTC") ?? .gmt
        guard let date = civilDate(year: year, month: month, day: day, calendar: utc),
              let moved = utc.date(byAdding: .day, value: days, to: date) else { return nil }
        let parts = utc.dateComponents([.year, .month, .day], from: moved)
        guard let y = parts.year, let m = parts.month, let d = parts.day else { return nil }
        return (y, m, d)
    }
}

extension Recap.Persona {
    /// The band of the day most of the work fell in, from tokens by local hour
    /// (24 entries, 0 = midnight). **Each case is a plain majority** — more than
    /// half of the tokens — so at most one can hold, checked in this order:
    ///
    /// - `nightOwl`: 21:00 through 04:59
    /// - `earlyBird`: 05:00 through 09:59
    /// - `dayShift`: 10:00 through 17:59
    /// - `allDay`: none of those holds (18:00–20:59 is a band of its own that
    ///   cannot win alone, on purpose: an evening person is an owl or all-day)
    ///
    /// Nil where there is no shape to read: not 24 hours, or no tokens in them.
    static func of(hours: [Int]) -> Recap.Persona? {
        guard hours.count == 24 else { return nil }
        guard let total = TokenTally.checkedSum(hours), total > 0 else { return nil }
        func share(_ range: Range<Int>) -> Double {
            Double(range.reduce(0) { $0 + hours[$1] }) / Double(total)
        }
        let night = share(21..<24) + share(0..<5)
        if night > 0.5 { return .nightOwl }
        if share(5..<10) > 0.5 { return .earlyBird }
        if share(10..<18) > 0.5 { return .dayShift }
        return .allDay
    }
}

extension Recap {
    /// The tokens-by-hour band that counts as late: 21:00 through 04:59.
    static let lateHours = Set([21, 22, 23, 0, 1, 2, 3, 4])
    /// Work before this local hour, after midnight, belongs to the night before.
    static let nightEndsAtHour = 5

    /// A stretch that begins at this local hour or later and is still going when the night ends is a morning's start.
    static let morningBeginsAtHour = 3

    /// The quiet that ends a stretch of work.
    static let workBreak: TimeInterval = 3 * 3600
    /// A stretch longer than this is a process left running, not a workday.
    static let longestWorkday: TimeInterval = 20 * 3600

    /// One stretch of work: when it ended, as minutes after the midnight of
    /// the day it belongs to (so past 1440 the next morning), and whether it
    /// ran past that midnight. **A stretch that begins before 05:00
    /// (`nightEndsAtHour`) belongs to the evening before** — 01:30 to 02:00
    /// after an early night is a late night, not a morning's start. **Unless it
    /// begins from 03:00 (`morningBeginsAtHour`) and runs on past 05:00, or
    /// begins after midnight and runs on past noon**: 04:50 to 17:00 is an
    /// early day, and was once told as the latest night of the year.
    struct Workday: Equatable, Sendable {
        let endMinute: Int
        let crossesMidnight: Bool
    }

    /// The instants of work the stretches are read from: a quarter-hour's
    /// start, and a session's own last record. None from a store without a
    /// time of day, whose times are invented.
    static func instants(of ledger: UsageLedger, from start: Date, until end: Date) -> [Date] {
        guard !ledger.hasAggregateTiming else { return [] }
        return ledger.slots.filter { $0.tokens > 0 && $0.start >= start && $0.start < end }.map(\.start)
            + ledger.sessions.filter { !$0.slots.isEmpty && $0.end >= start && $0.end < end }.map(\.end)
    }

    static func workdays(_ instants: [Date], calendar: Calendar) -> [Workday] {
        stretches(instants, calendar: calendar).map(\.workday)
    }

    /// The same stretches with when each began and ended, for a caller that
    /// says something about one of them (`YearStory.Late`).
    static func stretches(_ instants: [Date], calendar: Calendar) -> [(first: Date, last: Date, workday: Workday)] {
        let sorted = instants.sorted()
        guard var first = sorted.first else { return [] }
        var last = first
        var result: [(first: Date, last: Date, workday: Workday)] = []
        func close() {
            guard last.timeIntervalSince(first) <= longestWorkday else { return }
            let start = calendar.component(.hour, from: first), today = calendar.startOfDay(for: first)
            func passed(_ hour: Int) -> Bool { calendar.date(bySettingHour: hour, minute: 0, second: 0, of: today).map { last >= $0 } ?? false }
            let night = start < nightEndsAtHour && !(start >= morningBeginsAtHour && passed(nightEndsAtHour)) && !passed(12)
            let midnight = night ? calendar.date(byAdding: .day, value: -1, to: today) ?? today : today
            let next = calendar.date(byAdding: .day, value: 1, to: midnight) ?? midnight
            result.append((first, last, Workday(
                endMinute: Int(last.timeIntervalSince(midnight) / 60),
                crossesMidnight: last >= next
            )))
        }
        for instant in sorted.dropFirst() {
            if instant.timeIntervalSince(last) > workBreak {
                close()
                first = instant
            }
            last = instant
        }
        close()
        return result
    }

    /// A calendar day's, week's, month's or year's recap from the Token spend ledgers — the
    /// same input `SpendSummary.of` takes.
    ///
    /// **Everything is added up by `SpendSummary`** over `[start, end)`
    /// (`SpendSummary.of(_:from:until:)`) — totals, models, agents, projects,
    /// sessions, hours — so a recap and the Token spend pane cannot count one
    /// span two ways. What is worked out here is what the summary does not
    /// carry: the previous period, per-agent active days and the dates of them, per-model money, the
    /// late-night figures, the cache savings and the persona.
    ///
    /// **Calendar-bounded, to today.** A period still running ends at the end of
    /// today (`isInProgress`, `end`), and its previous period is cut to the same
    /// number of days (October 1–5 against September 1–5). A period that has
    /// not started is an empty recap, not an error. Nil only for a month outside
    /// 1...12.
    ///
    /// **Missing is nil.** See the field comments; the rules this adds:
    ///
    /// - `hours`: nil when any contributing store has only session- or
    ///   report-level timing, and when no quarter-hour work was recorded. The
    ///   shares behind `lateShare` and `persona` are of the quarter-hour tokens.
    /// - Late nights (`lateNights`, `latestMinute`) are read from **stretches
    ///   of work** (`workdays`): every agent's quarter-hours and sessions' last
    ///   records, split wherever nothing happened for `workBreak`. A stretch
    ///   ends at its last instant, measured from the midnight of the day it
    ///   began (one that began before 05:00 belongs to the evening before,
    ///   unless it was a morning's start: `Workday`), so
    ///   an all-nighter that stops at 07:00 finishes at 31:00 — later than
    ///   anything that stopped the same evening — and `latestMinute` is the
    ///   latest of them (shown on a clock, so 07:00). A stretch that runs past
    ///   its day's midnight is a late night; one that begins at 05:00 or later
    ///   is that day's. A stretch longer than `longestWorkday` is not
    ///   a person's day and is left out. It once took only 00:00–04:59: the
    ///   all-nighter read 04:45, and someone who always stopped at 23:50 got no
    ///   figure at all. Work with only day-level timing has no instants: where
    ///   `hours` is nil, both are floors.
    /// - `cacheHitRate`: the rule of `UsageLedger.cacheHitRate`, over the
    ///   contributing agents that vouch for their counts. One whose counts may
    ///   be missing or that has tokens no kind can claim is left out and its
    ///   tokens counted in `cacheUnmeasuredTokens`, which the cards state;
    ///   agents whose store records no cache (`SpendAgent.reportsCacheReads`)
    ///   are left out silently, having no cache to miss.
    /// - `cacheSavings`: per model, the work with no cache at all — reads and
    ///   writes both billed at the input rate (`withoutCache`) — less what it
    ///   was billed at (`TokenTally.costBreakdown`, long-context
    ///   tiers included), at the price `prices` holds for that raw model id and
    ///   the agent's plan vendor — the lookup the ledgers were priced with.
    ///   **From each day's own per-model tallies** (`LedgerDay.modelTallies`),
    ///   nothing prorated. A model with no price, or a day with no per-model
    ///   detail, adds nothing: the figure is a floor, and nil where no priced
    ///   cache read exists at all. A model that states no cache rate is billed
    ///   at its input rate, which saves nothing — a real zero for it.
    /// - Streaks are of the period's own days (`Recap.streaks`), not the whole
    ///   history `SpendSummary` counts.
    /// - `unpricedTokens` is the summary's: above zero, money is a floor.
    /// - Money is nil where nothing behind it was priced (`UsageLedger.shownCost`)
    ///   and for a day or month with no work; a part-priced total is its priced
    ///   subtotal, as the pane shows it.
    static func build(
        _ period: Period,
        from ledgers: [SpendAgent: UsageLedger],
        prices: [String: ModelPrice],
        now: Date = Date(),
        calendar: Calendar = Recap.calendar
    ) -> Recap? {
        guard let bounds = period.bounds(calendar: calendar) else { return nil }
        let start = bounds.start
        let today = calendar.startOfDay(for: now)
        let tomorrow = calendar.date(byAdding: .day, value: 1, to: today) ?? today
        let isInProgress = today >= start && today < bounds.end
        // Ends at the end of today while running; an unstarted period is empty.
        let end = min(bounds.end, max(start, tomorrow))

        let summary = SpendSummary.of(ledgers, from: start, until: end, now: now, calendar: calendar)
        let elapsedDays = summary.days.count
        // Only a first record inside the span moves anything: one before the
        // start leaves the whole period observed.
        let firstRecord = RecapPeriods.earliest(in: ledgers, calendar: calendar).map { calendar.startOfDay(for: $0) }
        let recordsBegin = firstRecord.flatMap { $0 > start && $0 < end ? $0 : nil }
        let inSpan: (Date) -> Bool = { $0 >= start && $0 < end }

        // A running period against the same number of days of the one before
        // (capped at its end: March 29 has no February 29); a finished one
        // against the whole of it. Either way the days are kept, and the
        // change is worked out per day (`RecapCopy.change`), so 31 days are
        // never weighed against 28 nor September against August 1–30. Days
        // before this Mac's first record are not part of the span.
        var previousTokens: Int?
        var previousDays: Int?
        if elapsedDays > 0, let previous = period.previous.bounds(calendar: calendar) {
            let same = calendar.date(byAdding: .day, value: elapsedDays, to: previous.start) ?? previous.end
            let until = isInProgress ? min(previous.end, same) : previous.end
            let from = max(previous.start, firstRecord ?? previous.start)
            if from < until {
                let before = SpendSummary.of(ledgers, from: from, until: until, now: now, calendar: calendar)
                if before.tokens > 0 {
                    previousTokens = before.tokens
                    previousDays = calendar.dateComponents([.day], from: from, to: until).day
                }
            }
        }

        let days = summary.days.map { day in
            Day(date: day.date, tokens: day.tokens, cost: Self.cost(day.cost, tokens: day.tokens, unpriced: day.unpricedTokens))
        }

        var months: [Month] = []
        if case .year = period {
            for month in 1...12 {
                let inMonth = summary.days.filter { calendar.component(.month, from: $0.date) == month }
                let tokens = inMonth.reduce(0) { $0 + $1.tokens }
                months.append(Month(
                    month: month,
                    tokens: tokens,
                    cost: Self.cost(
                        inMonth.reduce(0) { $0 + $1.cost }, tokens: tokens,
                        unpriced: inMonth.reduce(0) { $0 + $1.unpricedTokens }
                    ),
                    activeDays: inMonth.count { $0.tokens > 0 }
                ))
            }
        }

        // The earliest of the heaviest days: a tie is not a later day's.
        var busiest: Day?
        for day in days where day.tokens > (busiest?.tokens ?? 0) { busiest = day }

        // Read from the tools that record a time of day. A tool with only
        // session- or report-level timing would put its work at invented
        // hours, so it is left out of the shape — but **only it**: one such
        // tool with 0.1% of the month used to take the whole hour shape, the
        // timetable, the rhythm card and the persona away with it. What is
        // left out is counted (`untimedTokens`) and the cards say so.
        var hourSummary = summary
        var untimedTokens = 0
        if summary.hasAggregateTiming {
            hourSummary = SpendSummary.of(
                ledgers.filter { !$0.value.hasAggregateTiming }, from: start, until: end, now: now, calendar: calendar
            )
            untimedTokens = max(summary.tokens - hourSummary.tokens, 0)
        }
        var hours: [Int]?
        if hourSummary.hours.values.reduce(0, +) > 0 {
            hours = (0..<24).map { hourSummary.hours[$0] ?? 0 }
        }
        let hourTotal = hours?.reduce(0, +) ?? 0
        var peakHour: Int?
        var lateShare: Double?
        if let hours, hourTotal > 0 {
            // The earliest hour among equals, so a tie reads the same twice.
            var best = 0
            for hour in 1..<24 where hours[hour] > hours[best] { best = hour }
            peakHour = best
            lateShare = Double(Self.lateHours.reduce(0) { $0 + hours[$1] }) / Double(hourTotal)
        }

        let contributing = summary.agents.map(\.agent)
        var lookup = ModelPriceLookup(prices)
        var instants: [Date] = []
        var cacheTally = TokenTally()
        var cacheUnmeasured = 0
        var savings = 0.0
        var hasPricedCacheReads = false
        var modelMoney: [String: Double] = [:]

        for agent in contributing {
            guard let ledger = ledgers[agent] else { continue }

            instants += Self.instants(of: ledger, from: start, until: end)

            let span = ledger.days.filter { inSpan($0.date) }

            if agent.reportsCacheReads {
                switch ledger.cacheReading(in: span) {
                case .measured(let tally): cacheTally = cacheTally + tally
                case .unrecorded: break
                // Counted out of the rate, and said on the cards, instead of
                // taking the rate away: one small tool with partial counts
                // used to remove the cache tile from every card.
                case .unvouched:
                    cacheUnmeasured += summary.agents.first { $0.agent == agent }?.tokens ?? 0
                }
            }

            for day in span {
                for (raw, costs) in day.modelCosts {
                    modelMoney[ledger.modelNames[raw] ?? raw, default: 0] += costs.total
                }
                guard agent.reportsCacheReads else { continue }
                for (raw, tally) in day.modelTallies where tally.cacheRead > 0 || tally.cacheWrite > 0 {
                    guard tally.checkedTotal != nil else { continue }
                    guard let price = lookup.price(for: raw, vendor: agent.priceVendor) else { continue }
                    savings += tally.withoutCache.cost(at: price) - tally.cost(at: price)
                    if tally.cacheRead > 0 { hasPricedCacheReads = true }
                }
            }
        }

        let cacheInput = cacheTally.input + cacheTally.cacheWrite + cacheTally.cacheRead
        let cacheHitRate = cacheInput == 0 ? nil : Double(cacheTally.cacheRead) / Double(cacheInput)

        let tokens = summary.tokens
        func share(_ part: Int) -> Double { tokens > 0 ? min(Double(part) / Double(tokens), 1) : 0 }

        let agents = summary.agents.map { row -> AgentShare in
            let only = ledgers.filter { $0.key == row.agent }
            let own = SpendSummary.of(only, from: start, until: end, now: now, calendar: calendar)
            return AgentShare(
                agent: row.agent, tokens: row.tokens, share: share(row.tokens), activeDays: own.activeDays,
                cost: Self.cost(row.cost, tokens: row.tokens, unpriced: row.unpricedTokens),
                activeDates: Set(own.days.filter { $0.tokens > 0 }.map(\.date))
            )
        }

        let workdays = Self.workdays(instants, calendar: calendar)
        let latestMinute = workdays.map(\.endMinute).max()
        let lateNights = workdays.count { $0.crossesMidnight }

        let streaks = Self.streaks(of: days, isInProgress: isInProgress)

        return Recap(
            period: period,
            start: start,
            end: end,
            isInProgress: isInProgress,
            tokens: tokens,
            cost: Self.cost(summary.cost, tokens: tokens, unpriced: summary.unpricedTokens),
            unpricedTokens: summary.unpricedTokens,
            previousTokens: previousTokens,
            activeDays: summary.activeDays,
            elapsedDays: elapsedDays,
            sessions: summary.sessions.count,
            days: days,
            months: months,
            hours: hours,
            peakHour: peakHour,
            lateShare: lateShare,
            latestMinute: latestMinute,
            lateNights: lateNights,
            persona: hours.flatMap(Persona.of(hours:)),
            models: summary.models.map { model in
                ModelShare(name: model.name, tokens: model.tokens, share: share(model.tokens), cost: modelMoney[model.name])
            },
            agents: agents,
            projects: summary.projects.filter { $0.tokens > 0 }.map { project in
                ProjectShare(name: project.name, tokens: project.tokens, share: share(project.tokens), sessions: project.sessions)
            },
            cacheHitRate: cacheHitRate,
            cacheSavings: hasPricedCacheReads ? savings : nil,
            currentStreak: streaks.current,
            longestStreak: streaks.longest,
            busiestDay: busiest,
            currency: "USD",
            isPartial: summary.hasPartialCounts,
            recordsBegin: recordsBegin,
            previousDays: previousDays,
            untimedTokens: untimedTokens,
            cacheUnmeasuredTokens: cacheHitRate == nil ? 0 : cacheUnmeasured,
            calendar: calendar
        )
    }

    /// Money for some work, nil where there was no work or none of it had a
    /// price (`UsageLedger.shownCost`).
    private static func cost(_ cost: Double, tokens: Int, unpriced: Int) -> Double? {
        tokens > 0 ? UsageLedger.shownCost(cost, tokens: tokens, unpriced: unpriced) : nil
    }
}

private extension TokenTally {
    /// The same work with no cache at all, long-context bands included: every
    /// cache read **and every cache write** billed as fresh input. Writes
    /// carry a premium (1.25× or 2× input) that only exists because of the
    /// cache; leaving it in overstated what the work would cost without one.
    var withoutCache: TokenTally {
        var copy = self
        copy.input += cacheRead + cacheWrite
        copy.cacheRead = 0
        copy.cacheWrite = 0
        copy.cacheWrite1h = 0
        copy.contextBands = contextBands.mapValues(\.withoutCache)
        return copy
    }
}
