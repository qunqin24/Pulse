// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Negative counts in an older archive cannot increase a missing amount.
private func tokenDifference(_ lhs: Int, _ rhs: Int) -> Int {
    max(max(lhs, 0) - max(rhs, 0), 0)
}

/// The most of each quarter-hour and day Pulse has seen an agent's store
/// hold, so a store that deletes its old records does not take them out of
/// Token spend and the recaps.
///
/// These agents are read from whole stores into one ledger, with no record
/// of which file a figure came from, so history is kept as a high-water mark
/// rather than file by file (`TranscriptArchive`): while the readers stay the
/// same, a past quarter-hour's work only grows, so a later read holding less
/// means the store lost records. The ledger shown is the live one plus
/// whatever the marks hold beyond it.
///
/// - **Only a stable read raises the marks** (`AgentLedgers.canPersist`).
/// - **Marks are comparable only under the same readers**: after an
///   `AgentCache.version` bump, old marks stand only for days the new readers
///   see nothing on.
/// - **Quarter-hours are keyed by instant, days by the zone they were cut
///   in**; local-string keys would add every mark again after a zone change.
/// - **Its own unnumbered file**, never superseded with the `agent-<n>-*`
///   cache: that is rebuilt from the stores, this from nothing.
///
/// Known inaccuracies and the rest: see Docs/token-spend.md.
struct AgentArchive: Codable, Equatable {
    static let currentFormat = 1

    var format = AgentArchive.currentFormat
    /// The `AgentCache.version` the marks were taken under.
    var readings = AgentCache.version
    /// The time zone the day marks were cut in.
    var timeZone = AgentArchive.zone
    /// Classified tokens by quarter-hour (UTC quarter index since 1970), then
    /// raw model id.
    var slots: [String: [String: TokenTally]] = [:]
    /// Each quarter-hour's unclassified tokens, which a slot keeps without a
    /// model.
    var slotExtra: [String: Int] = [:]
    /// Classified tokens in no quarter-hour (aggregate records), by local day
    /// (`yyyy-MM-dd`, in `timeZone`) and model.
    var dayRest: [String: [String: TokenTally]] = [:]
    /// Unclassified tokens by local day and raw model id.
    var dayUnclassified: [String: [String: Int]] = [:]
    var hasAggregateTiming = false
    var hasPartialCounts = false
    var origin: UsageLedger.Origin?
    /// Sessions a stable read had and a later one did not, as they last
    /// read. Their money is kept as it was priced then.
    var sessions: [String: AgentCache.StoredSession] = [:]

    init() {}

    private enum CodingKeys: String, CodingKey {
        case format, readings, timeZone, slots, slotExtra, dayRest, dayUnclassified
        case hasAggregateTiming, hasPartialCounts, origin, sessions
    }

    /// Every field optional, so a field added later does not make the archive
    /// unreadable and drop the history.
    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        format = try container.decodeIfPresent(Int.self, forKey: .format) ?? Self.currentFormat
        readings = try container.decodeIfPresent(Int.self, forKey: .readings) ?? AgentCache.version
        timeZone = try container.decodeIfPresent(String.self, forKey: .timeZone) ?? Self.zone
        slots = try container.decodeIfPresent([String: [String: TokenTally]].self, forKey: .slots) ?? [:]
        slotExtra = try container.decodeIfPresent([String: Int].self, forKey: .slotExtra) ?? [:]
        dayRest = try container.decodeIfPresent([String: [String: TokenTally]].self, forKey: .dayRest) ?? [:]
        dayUnclassified = try container.decodeIfPresent([String: [String: Int]].self, forKey: .dayUnclassified) ?? [:]
        hasAggregateTiming = try container.decodeIfPresent(Bool.self, forKey: .hasAggregateTiming) ?? false
        hasPartialCounts = try container.decodeIfPresent(Bool.self, forKey: .hasPartialCounts) ?? false
        origin = try container.decodeIfPresent(UsageLedger.Origin.self, forKey: .origin)
        sessions = try container.decodeIfPresent([String: AgentCache.StoredSession].self, forKey: .sessions) ?? [:]
    }

    /// Whether an agent's history is kept this way. **Not Devin Desktop**:
    /// its records are counted only where they do not mirror Devin CLI's
    /// databases, so rows the CLI deletes would come back under Desktop while
    /// the CLI's marks still held them — counted twice.
    static func keeps(_ agent: SpendAgent) -> Bool { agent != .devinDesktop }

    /// The archive, an empty one when there is none yet, or **nil when a file
    /// is there and cannot be read** — damaged, or written by a later build —
    /// which must then be neither used nor overwritten.
    static func load(for agent: SpendAgent, directory: URL) -> AgentArchive? {
        let url = file(for: agent, directory: directory)
        guard FileManager.default.fileExists(atPath: url.path) else { return AgentArchive() }
        guard
            let data = try? Data(contentsOf: url),
            var archive = try? JSONDecoder().decode(AgentArchive.self, from: data),
            archive.format <= currentFormat
        else { return nil }
        // Only these sources changed how individual rows are interpreted in
        // version 17. Preserve deleted work on mixed days for other agents.
        if archive.readings == 16,
           ![.openCode, .kiloCLI, .grok, .kimiCLI, .devinCLI, .micode].contains(agent) {
            archive.readings = 17
        }
        return archive
    }

    func save(for agent: SpendAgent, directory: URL) {
        guard !Task.isCancelled, let data = try? JSONEncoder().encode(self) else { return }
        if directory == PulseStorage.directory { PulseStorage.prepare() }
        try? data.write(to: Self.file(for: agent, directory: directory), options: .atomic)
    }

    static func file(for agent: SpendAgent, directory: URL) -> URL {
        directory.appending(path: "archive-agent-\(agent.rawValue).json")
    }

    /// Raises the marks to a stable read — and to the stable read before it,
    /// whose sessions missing now are kept. Returns whether anything moved.
    mutating func absorb(_ live: UsageLedger, previous: UsageLedger? = nil) -> Bool {
        let now = Marks(live)
        var next = aligned(to: now)
        if let previous { next.raise(to: Marks(previous)) }
        next.raise(to: now)
        if !live.days.isEmpty {
            next.origin = live.origin
            next.hasAggregateTiming = next.hasAggregateTiming || live.hasAggregateTiming
            next.hasPartialCounts = next.hasPartialCounts || live.hasPartialCounts
        }

        let liveIDs = Set(live.sessions.map(\.id))
        for session in previous?.sessions ?? [] where !liveIDs.contains(session.id) {
            next.sessions[session.id] = AgentCache.StoredSession(session)
        }
        for id in liveIDs { next.sessions[id] = nil }

        guard next != self else { return false }
        self = next
        return true
    }

    private mutating func raise(to marks: Marks) {
        for (key, models) in marks.slots {
            for (model, tally) in models { slots[key, default: [:]][model] = slots[key]?[model]?.highest(tally) ?? tally }
        }
        for (key, extra) in marks.slotExtra { slotExtra[key] = max(slotExtra[key] ?? 0, extra) }
        for (day, models) in marks.dayRest {
            for (model, tally) in models { dayRest[day, default: [:]][model] = dayRest[day]?[model]?.highest(tally) ?? tally }
        }
        for (day, models) in marks.dayUnclassified {
            for (model, count) in models { dayUnclassified[day, default: [:]][model] = max(dayUnclassified[day]?[model] ?? 0, count) }
        }
    }

    /// The marks made comparable with a live ledger read now: day marks moved
    /// into this zone, and marks from other readers cut to the days the live
    /// ledger has nothing on. Applied before raising **and** before showing,
    /// so a read too unsettled to raise anything shows no stale mark either.
    func aligned(to live: Marks) -> AgentArchive {
        var next = self
        let seen = live.days
        if next.timeZone != Self.zone {
            let old = TimeZone(identifier: next.timeZone) ?? .current
            let move = { (day: String) -> String? in
                let formatter = DateFormatter()
                formatter.locale = Locale(identifier: "en_US_POSIX")
                formatter.timeZone = old
                formatter.dateFormat = "yyyy-MM-dd HH:mm"
                return formatter.date(from: "\(day) 12:00").map(Self.dayKey(for:))
            }
            let quiet = { (day: String) -> Bool in
                guard let date = Self.date(ofDay: day, calendar: .current) else { return false }
                for offset in [-1, 0, 1] {
                    guard let near = Calendar.current.date(byAdding: .day, value: offset, to: date) else { continue }
                    if seen.contains(Self.dayKey(for: near)) { return false }
                }
                return true
            }
            var rest: [String: [String: TokenTally]] = [:]
            for (day, models) in next.dayRest {
                guard let moved = move(day), quiet(moved) else { continue }
                for (model, tally) in models { rest[moved, default: [:]][model] = rest[moved]?[model]?.highest(tally) ?? tally }
            }
            var unclassified: [String: [String: Int]] = [:]
            for (day, models) in next.dayUnclassified {
                guard let moved = move(day), quiet(moved) else { continue }
                for (model, count) in models { unclassified[moved, default: [:]][model] = max(unclassified[moved]?[model] ?? 0, count) }
            }
            next.dayRest = rest
            next.dayUnclassified = unclassified
            next.timeZone = Self.zone
        }
        if next.readings != AgentCache.version {
            next.slots = next.slots.filter { !seen.contains(Self.day(ofSlot: $0.key)) }
            next.slotExtra = next.slotExtra.filter { !seen.contains(Self.day(ofSlot: $0.key)) }
            next.dayRest = next.dayRest.filter { !seen.contains($0.key) }
            next.dayUnclassified = next.dayUnclassified.filter { !seen.contains($0.key) }
            // What the old readers flagged is not the new ones' to answer for.
            next.hasAggregateTiming = false
            next.hasPartialCounts = false
            next.readings = AgentCache.version
        }
        return next
    }

    /// The live ledger with what the marks hold beyond it added in — priced
    /// now, at today's rates — and the kept sessions that the added work can
    /// account for. The live ledger itself when the marks hold nothing more.
    func merged(
        into live: UsageLedger,
        prices: [String: ModelPrice],
        vendor: String? = nil,
        calendar: Calendar = .current
    ) -> UsageLedger {
        let now = Marks(live)
        let marks = aligned(to: now)

        var events: [String: [String: TokenTally]] = [:]
        for (key, models) in marks.slots {
            guard let start = Self.start(ofSlot: key) else { continue }
            for (model, high) in models {
                let more = high.beyond(now.slots[key]?[model] ?? TokenTally())
                if more.total > 0 { events[UsageLedgerReader.slotKey(for: start), default: [:]][model] = more }
            }
        }
        var extras: [Date: Int] = [:]
        for (key, high) in marks.slotExtra where high > now.slotExtra[key] ?? 0 {
            guard let start = Self.start(ofSlot: key) else { continue }
            extras[start] = tokenDifference(high, now.slotExtra[key] ?? 0)
        }
        // Keyed at the day's midnight so the shared pricing pass places them
        // on their day; their slots are not used.
        var rest: [String: [String: TokenTally]] = [:]
        for (day, models) in marks.dayRest {
            for (model, high) in models {
                let more = high.beyond(now.dayRest[day]?[model] ?? TokenTally())
                if more.total > 0 { rest["\(day) 00:00", default: [:]][model] = more }
            }
        }
        var unclassified: [String: [String: Int]] = [:]
        for (day, models) in marks.dayUnclassified {
            for (model, high) in models where high > now.dayUnclassified[day]?[model] ?? 0 {
                unclassified[day, default: [:]][model] =
                    tokenDifference(high, now.dayUnclassified[day]?[model] ?? 0)
            }
        }
        guard !events.isEmpty || !extras.isEmpty || !rest.isEmpty || !unclassified.isEmpty else { return live }

        let pricedEvents = UsageLedgerReader.price(events, with: prices, calendar: calendar, vendor: vendor)
        let pricedRest = UsageLedgerReader.price(rest, with: prices, calendar: calendar, vendor: vendor)

        var days: [Date: LedgerDay] = [:]
        var counted = TokenCountSum()
        for day in live.days where counted.add(day.tokens) { days[calendar.startOfDay(for: day.date)] = day }
        var room: [Date: Int] = [:]
        for day in pricedEvents.days + pricedRest.days where day.tokens > 0 {
            guard counted.add(day.tokens) else { continue }
            let date = calendar.startOfDay(for: day.date)
            days[date] = Self.combine(days[date], day)
            room[date] = addingTokens(room[date] ?? 0, day.tokens)
        }
        var names = live.modelNames.merging(pricedEvents.modelNames) { kept, _ in kept }
            .merging(pricedRest.modelNames) { kept, _ in kept }
        var unpriced = Set(live.unpricedModels).union(pricedEvents.unpricedModels).union(pricedRest.unpricedModels)
        var lookup = ModelPriceLookup(prices)
        for (key, models) in unclassified.sorted(by: { $0.key < $1.key }) {
            guard let date = Self.date(ofDay: key, calendar: calendar) else { continue }
            let total = TokenTally.checkedSum(Array(models.values))
            guard counted.add(total), let count = total else { continue }
            let added = LedgerDay(
                date: date, tokens: count, cost: 0, unpricedTokens: count, models: models,
                modelUnclassifiedTokens: models
            )
            days[date] = Self.combine(days[date], added)
            room[date] = addingTokens(room[date] ?? 0, count)
            // Named where the price list names it; never priced.
            for model in models.keys {
                if let price = lookup.price(for: model, vendor: vendor) {
                    if names[model] == nil, let name = price.name { names[model] = name }
                } else {
                    unpriced.insert(model)
                }
            }
        }

        var slotsByStart: [Date: UsageLedger.Slot] = [:]
        var timed = TokenCountSum()
        for slot in live.slots where timed.add(slot.tokens) { slotsByStart[slot.start] = slot }
        for slot in pricedEvents.slots where timed.add(slot.tokens) {
            slotsByStart[slot.start] = Self.combine(slotsByStart[slot.start], slot)
        }
        for (start, extra) in extras where timed.add(extra) {
            let added = UsageLedger.Slot(start: start, tokens: extra, cost: 0, unpricedTokens: extra)
            slotsByStart[start] = Self.combine(slotsByStart[start], added)
        }

        var merged = live
        merged.days = Self.calendarDays(days, calendar: calendar)
        merged.earliest = merged.days.first?.date
        // A skipped day can no longer be reconciled with the finer time series.
        let losesTiming = counted.isPartial || timed.isPartial
        merged.slots = losesTiming ? [] : slotsByStart.values.sorted { $0.start < $1.start }
        if counted.isPartial {
            let accepted = Set(days.values.flatMap { $0.models.keys })
            names = names.filter { accepted.contains($0.key) }
            unpriced.formIntersection(accepted)
        }
        merged.modelNames = names
        merged.unpricedModels = unpriced.sorted()
        // Hours are withheld only when what was added has no hour of its own.
        merged.hasAggregateTiming = live.hasAggregateTiming || losesTiming
            || marks.hasAggregateTiming && (!rest.isEmpty || !unclassified.isEmpty)
        merged.hasPartialCounts = live.hasPartialCounts || marks.hasPartialCounts || losesTiming
            || pricedEvents.hasPartialCounts || pricedRest.hasPartialCounts
        if live.days.isEmpty, let origin = marks.origin { merged.origin = origin }
        merged.sessions = (live.sessions + marks.keptSessions(within: room, live: live, calendar: calendar))
            .sorted { $0.end > $1.end }
        return merged
    }

    /// The kept sessions whose work the added days can hold, oldest first.
    ///
    /// **A session is shown only if the tokens it lost are still lost.** When
    /// the store folded a deleted session's messages into another one that is
    /// still there, the days have nothing added for them, and showing the old
    /// row as well would count a project's work twice.
    private func keptSessions(within room: [Date: Int], live: UsageLedger, calendar: Calendar) -> [UsageLedger.Session] {
        var room = room
        let liveIDs = Set(live.sessions.map(\.id))
        var kept: [UsageLedger.Session] = []
        let ordered = sessions.values.sorted { $0.start != $1.start ? $0.start < $1.start : $0.id < $1.id }
        for stored in ordered where !liveIDs.contains(stored.id) {
            let session = stored.session
            var byDay: [Date: Int] = [:]
            var counted = TokenCountSum()
            if !session.days.isEmpty {
                for day in session.days where counted.add(day.tokens) {
                    let date = calendar.startOfDay(for: day.date)
                    byDay[date] = addingTokens(byDay[date] ?? 0, day.tokens)
                }
            } else if !session.slots.isEmpty {
                for slot in session.slots where counted.add(slot.tokens) {
                    let date = calendar.startOfDay(for: slot.start)
                    byDay[date] = addingTokens(byDay[date] ?? 0, slot.tokens)
                }
            } else {
                guard counted.add(session.tokens) else { continue }
                byDay[calendar.startOfDay(for: session.start)] = session.tokens
            }
            guard !counted.isPartial, counted.total == session.tokens,
                  byDay.allSatisfy({ room[$0.key, default: 0] >= $0.value })
            else { continue }
            for (day, tokens) in byDay { room[day, default: 0] -= tokens }
            kept.append(session)
        }
        return kept
    }

    /// One ledger in the archive's terms.
    struct Marks {
        var slots: [String: [String: TokenTally]] = [:]
        var slotExtra: [String: Int] = [:]
        var dayRest: [String: [String: TokenTally]] = [:]
        var dayUnclassified: [String: [String: Int]] = [:]

        init(_ ledger: UsageLedger) {
            var inSlots: [String: [String: TokenTally]] = [:]
            for slot in ledger.slots {
                let key = AgentArchive.slotKey(for: slot.start)
                let day = AgentArchive.dayKey(for: slot.start)
                var classified = 0
                for (model, tally) in slot.models {
                    slots[key, default: [:]][model] = (slots[key]?[model] ?? TokenTally()) + tally
                    inSlots[day, default: [:]][model] = (inSlots[day]?[model] ?? TokenTally()) + tally
                    classified = addingTokens(classified, tally.total)
                }
                if slot.tokens > classified {
                    let extra = tokenDifference(slot.tokens, classified)
                    slotExtra[key] = addingTokens(slotExtra[key] ?? 0, extra)
                }
            }
            for day in ledger.days {
                let key = AgentArchive.dayKey(for: day.date)
                for (model, tally) in day.modelTallies {
                    let rest = tally.beyond(inSlots[key]?[model] ?? TokenTally())
                    if rest.total > 0 { dayRest[key, default: [:]][model] = rest }
                }
                for (model, count) in day.modelUnclassifiedTokens where count > 0 {
                    dayUnclassified[key, default: [:]][model] = count
                }
            }
        }

        var days: Set<String> {
            Set(slots.keys.map(AgentArchive.day(ofSlot:)))
                .union(slotExtra.keys.map(AgentArchive.day(ofSlot:)))
                .union(dayRest.keys).union(dayUnclassified.keys)
        }
    }

    private static let dayFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }()

    static func dayKey(for date: Date) -> String { dayFormatter.string(from: date) }

    /// The zone the day keys are cut in now.
    static var zone: String { dayFormatter.timeZone.identifier }

    /// A quarter-hour's key: its UTC quarter index since 1970.
    static func slotKey(for start: Date) -> String {
        String(Int((start.timeIntervalSince1970 / (15 * 60)).rounded(.down)))
    }

    static func start(ofSlot key: String) -> Date? {
        Int(key).map { Date(timeIntervalSince1970: Double($0) * 15 * 60) }
    }

    /// A quarter-hour's local day now.
    static func day(ofSlot key: String) -> String { start(ofSlot: key).map(dayKey(for:)) ?? key }

    private static func date(ofDay key: String, calendar: Calendar) -> Date? {
        UsageLedgerReader.slotDate("\(key) 00:00").map { calendar.startOfDay(for: $0) }
    }

    private static func combine(_ base: LedgerDay?, _ added: LedgerDay) -> LedgerDay {
        guard let base else { return added }
        return LedgerDay(
            date: base.date,
            tokens: addingTokens(base.tokens, added.tokens),
            cost: base.cost + added.cost,
            unpricedTokens: addingTokens(base.unpricedTokens, added.unpricedTokens),
            models: base.models.merging(added.models) { addingTokens($0, $1) },
            tally: base.tally + added.tally,
            modelTallies: base.modelTallies.merging(added.modelTallies) { $0 + $1 },
            modelCosts: base.modelCosts.merging(added.modelCosts, uniquingKeysWith: +),
            modelUnclassifiedTokens: base.modelUnclassifiedTokens.merging(added.modelUnclassifiedTokens) {
                addingTokens($0, $1)
            }
        )
    }

    private static func combine(_ base: UsageLedger.Slot?, _ added: UsageLedger.Slot) -> UsageLedger.Slot {
        guard let base else { return added }
        return UsageLedger.Slot(
            start: base.start,
            tokens: addingTokens(base.tokens, added.tokens),
            cost: base.cost + added.cost,
            unpricedTokens: addingTokens(base.unpricedTokens, added.unpricedTokens),
            models: base.models.merging(added.models) { $0 + $1 },
            timings: base.timings,
            modelCosts: base.modelCosts.merging(added.modelCosts, uniquingKeysWith: +)
        )
    }

    /// Ascending, with the quiet days between filled in, as every ledger's
    /// days are.
    private static func calendarDays(_ days: [Date: LedgerDay], calendar: Calendar) -> [LedgerDay] {
        guard let first = days.keys.min(), let last = days.keys.max() else { return [] }
        var filled: [LedgerDay] = []
        var cursor = first
        while cursor <= last {
            filled.append(days[cursor] ?? LedgerDay(date: cursor, tokens: 0, cost: 0, unpricedTokens: 0, models: [:]))
            guard let next = calendar.date(byAdding: .day, value: 1, to: cursor), next > cursor else { break }
            cursor = calendar.startOfDay(for: next)
        }
        return filled
    }
}

extension TokenTally {
    /// Each kind at the larger of the two.
    func highest(_ other: TokenTally) -> TokenTally {
        TokenTally(
            input: max(input, other.input),
            cacheWrite: max(cacheWrite, other.cacheWrite),
            cacheRead: max(cacheRead, other.cacheRead),
            output: max(output, other.output),
            cacheWrite1h: max(cacheWrite1h, other.cacheWrite1h),
            repliesWithoutCacheFields: max(repliesWithoutCacheFields, other.repliesWithoutCacheFields),
            contextBands: contextBands.merging(other.contextBands) { $0.highest($1) }
        )
    }

    /// What this holds beyond another tally, kind by kind and never below
    /// zero.
    func beyond(_ other: TokenTally) -> TokenTally {
        var bands: [Int: TokenTally] = [:]
        for (band, tally) in contextBands {
            let more = tally.beyond(other.contextBands[band] ?? TokenTally())
            if more.total > 0 { bands[band] = more }
        }
        return TokenTally(
            input: tokenDifference(input, other.input),
            cacheWrite: tokenDifference(cacheWrite, other.cacheWrite),
            cacheRead: tokenDifference(cacheRead, other.cacheRead),
            output: tokenDifference(output, other.output),
            cacheWrite1h: tokenDifference(cacheWrite1h, other.cacheWrite1h),
            repliesWithoutCacheFields: tokenDifference(repliesWithoutCacheFields, other.repliesWithoutCacheFields),
            contextBands: bands
        )
    }
}
