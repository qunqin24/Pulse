// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import PulseRust

/// Ledgers to and from the Rust core. A rollup sends only the fields it reads.
/// Nil means the core could not take the work and Swift does it.
enum RustLedger {
    /// The core counts Gregorian days in a named zone; anything else stays in
    /// Swift.
    private static func zone(_ calendar: Calendar = .current) -> String? {
        calendar.identifier == .gregorian && calendar.timeZone == TimeZone.current
            ? calendar.timeZone.identifier : nil
    }

    private static func seconds(_ date: Date) -> Double { date.timeIntervalSinceReferenceDate }
    private static func date(_ seconds: Double) -> Date { Date(timeIntervalSinceReferenceDate: seconds) }

    // MARK: Records to Swift

    private static func slot(_ record: SlotRecord) -> UsageLedger.Slot {
        UsageLedger.Slot(
            start: date(record.start), tokens: Int(record.tokens), cost: record.cost,
            unpricedTokens: Int(record.unpricedTokens), models: record.models.mapValues(RustCalc.tally),
            timings: record.timings.mapValues {
                ReplyTiming(outputTokens: Int($0.outputTokens), seconds: $0.seconds, replies: Int($0.replies),
                            firstTokenSeconds: $0.firstTokenSeconds, firstTokenTurns: Int($0.firstTokenTurns))
            },
            modelCosts: record.modelCosts
        )
    }

    private static func day(_ record: DayRecord) -> LedgerDay {
        var day = LedgerDay(
            date: date(record.date), tokens: Int(record.tokens), cost: record.cost,
            unpricedTokens: Int(record.unpricedTokens), models: record.models.mapValues(Int.init)
        )
        day.tally = RustCalc.tally(record.tally)
        day.modelTallies = record.modelTallies.mapValues(RustCalc.tally)
        day.modelCosts = record.modelCosts.mapValues {
            TokenCost(input: $0.input, cacheWrite: $0.cacheWrite, cacheRead: $0.cacheRead, output: $0.output)
        }
        day.modelUnclassifiedTokens = record.unclassified.mapValues(Int.init)
        return day
    }

    private static func session(_ record: SessionRecord) -> UsageLedger.Session {
        UsageLedger.Session(
            id: record.id, name: record.name, title: record.title, isReview: record.isReview,
            project: record.project.map {
                let identity: UsageProject.Identity = switch $0.kind {
                case "directory": .directory($0.value)
                case "label": .label($0.value)
                default: .source($0.value)
                }
                return UsageProject(identity: identity, name: $0.name)
            },
            start: date(record.start), end: date(record.end), tokens: Int(record.tokens), cost: record.cost,
            unpricedTokens: Int(record.unpricedTokens), slots: record.slots.map(slot),
            days: record.days.map {
                UsageLedger.Session.Day(date: date($0.date), tokens: Int($0.tokens), cost: $0.cost,
                                        unpricedTokens: Int($0.unpricedTokens))
            }
        )
    }

    private static func ledger(_ record: LedgerRecord) -> UsageLedger {
        var ledger = UsageLedger(
            days: record.days.map(day), earliest: record.earliest.map(date),
            unpricedModels: record.unpricedModels, modelNames: record.modelNames, slots: record.slots.map(slot)
        )
        ledger.origin = UsageLedger.Origin(rawValue: record.origin) ?? .localTranscripts
        ledger.currency = record.currency
        ledger.hasAggregateTiming = record.hasAggregateTiming
        ledger.hasPartialCounts = record.hasPartialCounts
        ledger.reportsCacheReads = record.reportsCacheReads
        ledger.sessions = record.sessions.map(session)
        return ledger
    }

    // MARK: Swift to records

    private static func timing(_ timing: ReplyTiming) -> TimingRecord {
        TimingRecord(
            outputTokens: Int64(timing.outputTokens), seconds: timing.seconds, replies: Int64(timing.replies),
            firstTokenSeconds: timing.firstTokenSeconds, firstTokenTurns: Int64(timing.firstTokenTurns)
        )
    }

    private static let noTally = TallyRecord(
        input: 0, cacheWrite: 0, cacheRead: 0, output: 0, cacheWrite1h: 0, repliesWithoutCacheFields: 0, bands: []
    )

    private static func slotRecord(
        _ slot: UsageLedger.Slot, models: Bool = false, timings: Bool = false, costs: Bool = false
    ) -> SlotRecord {
        SlotRecord(
            start: seconds(slot.start), tokens: Int64(slot.tokens), cost: slot.cost,
            unpricedTokens: Int64(slot.unpricedTokens),
            models: models ? slot.models.mapValues(RustCalc.tally) : [:],
            timings: timings ? slot.timings.mapValues(timing) : [:],
            modelCosts: costs ? slot.modelCosts : [:]
        )
    }

    /// `detail` carries the per-model maps and the tally; without it a day is
    /// only its date and totals.
    private static func dayRecord(_ day: LedgerDay, detail: Bool) -> DayRecord {
        DayRecord(
            date: seconds(day.date), tokens: Int64(day.tokens), cost: day.cost,
            unpricedTokens: Int64(day.unpricedTokens),
            models: detail ? day.models.mapValues(Int64.init) : [:],
            tally: detail ? RustCalc.tally(day.tally) : noTally,
            modelTallies: detail ? day.modelTallies.mapValues(RustCalc.tally) : [:],
            modelCosts: detail ? day.modelCosts.mapValues {
                CostRecord(input: $0.input, cacheWrite: $0.cacheWrite, cacheRead: $0.cacheRead, output: $0.output)
            } : [:],
            unclassified: detail ? day.modelUnclassifiedTokens.mapValues(Int64.init) : [:]
        )
    }

    private static func record(
        _ ledger: UsageLedger?, days: [DayRecord] = [], slots: [SlotRecord] = []
    ) -> LedgerRecord {
        LedgerRecord(
            origin: ledger?.origin.rawValue ?? "localTranscripts", currency: ledger?.currency,
            hasAggregateTiming: ledger?.hasAggregateTiming ?? false,
            hasPartialCounts: ledger?.hasPartialCounts ?? false,
            reportsCacheReads: ledger?.reportsCacheReads ?? true,
            days: days, earliest: ledger?.earliest.map(seconds),
            unpricedModels: ledger?.unpricedModels ?? [], modelNames: ledger?.modelNames ?? [:],
            slots: slots, sessions: []
        )
    }

    private static func buckets(_ buckets: [String: [String: TokenTally]]) -> [BucketRecord] {
        buckets.map { BucketRecord(key: $0.key, models: $0.value.mapValues(RustCalc.tally)) }
    }

    // MARK: Pricing and stores

    static func priced(
        _ days: [String: [String: TokenTally]], with prices: [String: ModelPrice], calendar: Calendar,
        vendor: String?, timings: [String: [String: ReplyTiming]]
    ) -> UsageLedger? {
        guard let zone = zone(calendar),
              let priced = pricedLedger(
                book: RustCalc.book(prices), days: buckets(days),
                timings: timings.map { SlotTimingRecord(key: $0.key, models: $0.value.mapValues(timing)) },
                zone: zone, vendor: vendor)
        else { return nil }
        RustMode.used("pricedLedger")
        return ledger(priced)
    }

    static func sessions(
        _ files: [String: FileCache.Entry], provider: Provider, prices: [String: ModelPrice]
    ) -> [UsageLedger.Session]? {
        guard let zone = zone(),
              let rows = transcriptSessions(
                book: RustCalc.book(prices),
                files: files.map {
                    FileRecord(path: $0.key, days: buckets($0.value.days), title: $0.value.title,
                               cwd: $0.value.cwd, isReview: $0.value.isReview == true)
                },
                provider: provider.rawValue, zone: zone)
        else { return nil }
        RustMode.used("transcriptSessions")
        return rows.map(session)
    }

    static func build(
        _ records: [AgentUsageRecord], prices: [String: ModelPrice], namespace: String, vendor: String?,
        calendar: Calendar, origin: UsageLedger.Origin
    ) -> UsageLedger? {
        guard let zone = zone(calendar), origin == .localTranscripts || origin == .importedRecords,
              let built = agentLedger(
                book: RustCalc.book(prices),
                records: records.map {
                    AgentRecord(
                        timestamp: seconds($0.timestamp), model: $0.model, tally: RustCalc.tally($0.tally),
                        sessionId: $0.sessionID, sessionName: $0.sessionName, title: $0.title,
                        project: $0.project, deduplicationId: $0.deduplicationID,
                        unclassifiedTokens: Int64($0.unclassifiedTokens), isAggregate: $0.isAggregate,
                        isPartial: $0.isPartial)
                },
                namespace: namespace, vendor: vendor, imported: origin == .importedRecords, zone: zone)
        else { return nil }
        RustMode.used("agentLedger")
        return ledger(built)
    }

    static func openCode(
        _ scan: OpenCodeScan, at file: URL, prices: [String: ModelPrice], vendor: String?
    ) -> UsageLedger? {
        guard let zone = zone(),
              let read = scan.ledger(book: RustCalc.book(prices), path: file.path, vendor: vendor, zone: zone)
        else { return nil }
        RustMode.used("openCode")
        return ledger(read)
    }

    static func store(_ name: String, roots: [URL], prices: [String: ModelPrice]) -> UsageLedger? {
        guard !Task.isCancelled, let zone = zone(),
              let read = storeLedger(book: RustCalc.book(prices), store: name, roots: roots.map(\.path), zone: zone)
        else { return nil }
        RustMode.used(name)
        return ledger(read)
    }

    // MARK: Rollups

    static func spend(_ ledger: UsageLedger, since start: Date) -> (tokens: Int, cost: Double)? {
        let slots = ledger.slots.filter { $0.start >= start }.map { slotRecord($0) }
        guard let total = ledgerSpend(record: record(nil, slots: slots), since: seconds(start)) else { return nil }
        RustMode.used("spend")
        return (Int(total.tokens), total.cost)
    }

    private static func overlapping(_ ledger: UsageLedger, _ start: Date, _ end: Date) -> [UsageLedger.Slot] {
        ledger.slots.filter { $0.start < end && $0.start.addingTimeInterval(15 * 60) > start }
    }

    static func cost(_ ledger: UsageLedger, from start: Date, to end: Date) -> Double? {
        RustMode.used("cost")
        return ledgerCost(
            record: record(nil, slots: overlapping(ledger, start, end).map { slotRecord($0) }),
            from: seconds(start), to: seconds(end))
    }

    static func tokens(_ ledger: UsageLedger, from start: Date, to end: Date) -> Double? {
        RustMode.used("tokens")
        return ledgerTokens(
            record: record(nil, slots: overlapping(ledger, start, end).map { slotRecord($0) }),
            from: seconds(start), to: seconds(end))
    }

    static func cost(
        _ ledger: UsageLedger, from start: Date, to end: Date, models includes: (String) -> Bool
    ) -> MoneyAnswer? {
        let slots = overlapping(ledger, start, end)
        let accepted = Set(slots.flatMap(\.modelCosts.keys)).filter(includes)
        // Only whether a slot kept its models is read, not their counts.
        let records = slots.map { slot in
            var record = slotRecord(slot, costs: true)
            if !slot.models.isEmpty { record.models = ["": noTally] }
            return record
        }
        RustMode.used("costModels")
        return ledgerCostModels(record: record(nil, slots: records), from: seconds(start), to: seconds(end),
                                models: Array(accepted))
    }

    static func total(_ days: [LedgerDay]) -> (tokens: Int, cost: Double, unpriced: Int) {
        RustMode.used("totals")
        let total = ledgerTotals(record: record(nil, days: days.map { dayRecord($0, detail: false) }))
        return (Int(total.tokens), total.cost, Int(total.unpriced))
    }

    /// Days are distinct and ascending, so the last `count + 1` of them cover
    /// any span of `count` calendar days.
    private static func tail(_ ledger: UsageLedger, _ count: Int) -> ArraySlice<LedgerDay> {
        ledger.days.suffix(max(min(count, ledger.days.count), 0) + 1)
    }

    static func recent(_ ledger: UsageLedger, _ count: Int, now: Date) -> [LedgerDay]? {
        guard let zone = zone() else { return nil }
        let held = tail(ledger, count)
        guard let dates = ledgerRecent(
            record: record(nil, days: held.map { dayRecord($0, detail: false) }),
            count: Int64(count), now: seconds(now), zone: zone)
        else { return nil }
        RustMode.used("recent")
        let calendar = Calendar.current
        let byDate = Dictionary(held.map { (calendar.startOfDay(for: $0.date), $0) }) { kept, _ in kept }
        return dates.map {
            let day = date($0)
            return byDate[calendar.startOfDay(for: day)] ?? LedgerDay(date: day, tokens: 0, cost: 0, unpricedTokens: 0, models: [:])
        }
    }

    static func cacheReading(_ ledger: UsageLedger, in span: [LedgerDay]) -> UsageLedger.CacheReading? {
        let answer = ledgerCacheReading(record: record(ledger, days: span.map { dayRecord($0, detail: true) }))
        RustMode.used("cacheReading")
        switch answer.state {
        case "measured": return answer.tally.map { .measured(RustCalc.tally($0)) }
        case "unrecorded": return .unrecorded
        default: return .unvouched
        }
    }

    private static func detailed(_ ledger: UsageLedger, _ days: ArraySlice<LedgerDay>) -> LedgerRecord {
        record(ledger, days: days.map { dayRecord($0, detail: true) })
    }

    static func cacheRates(_ ledger: UsageLedger, overLast count: Int) -> [UsageLedger.ModelCacheRate]? {
        guard let zone = zone(),
              let rates = ledgerCacheRates(record: detailed(ledger, tail(ledger, count)), count: Int64(count),
                                           now: seconds(Date()), zone: zone)
        else { return nil }
        RustMode.used("cacheRates")
        return rates.map { .init(name: $0.name, rate: $0.rate, inputTokens: Int($0.inputTokens)) }
    }

    static func speeds(_ ledger: UsageLedger, since start: Date) -> [UsageLedger.ModelSpeed]? {
        let slots = ledger.slots.filter { $0.start >= start && !$0.timings.isEmpty }
            .map { slotRecord($0, timings: true) }
        guard let speeds = ledgerSpeeds(record: record(ledger, slots: slots), since: seconds(start))
        else { return nil }
        RustMode.used("speeds")
        return speeds.map {
            .init(name: $0.name, tokensPerSecond: $0.tokensPerSecond, firstToken: $0.firstToken,
                  outputTokens: Int($0.outputTokens))
        }
    }

    static func shares(
        _ ledger: UsageLedger, overLast count: Int
    ) -> [(name: String, tokens: Int, share: Double)]? {
        guard let zone = zone(),
              let shares = ledgerShares(record: detailed(ledger, tail(ledger, count)), count: Int64(count),
                                        now: seconds(Date()), zone: zone)
        else { return nil }
        RustMode.used("shares")
        return shares.map { (name: $0.name, tokens: Int($0.tokens), share: $0.share) }
    }

    static func topModel(
        _ ledger: UsageLedger, overLast count: Int
    ) -> (found: (name: String, share: Double)?, asked: Bool)? {
        guard let zone = zone() else { return nil }
        // A quiet span falls back to the whole history, so it is sent too.
        let held = tail(ledger, count)
        let start = Calendar.current.date(byAdding: .day, value: -(count - 1),
                                          to: Calendar.current.startOfDay(for: Date())) ?? .distantPast
        let days = held.contains { $0.date >= start && $0.tokens > 0 } ? held : ledger.days[...]
        guard let answer = ledgerTopModel(record: detailed(ledger, days), count: Int64(count),
                                          now: seconds(Date()), zone: zone)
        else { return nil }
        RustMode.used("topModel")
        return (answer.found.map { (name: $0.name, share: $0.share) }, true)
    }

    static func adding(_ ledgers: [UsageLedger]) -> UsageLedger? {
        // A sum keeps only each day's models and kinds. Its quarter-hours are
        // the ledgers' own, listed together, so they are not sent across: a
        // year of them costs far more to convert than to add.
        guard let zone = zone(),
              let sum = ledgerAdd(
                records: ledgers.map {
                    record($0, days: $0.days.map { day in
                        var row = dayRecord(day, detail: false)
                        row.models = day.models.mapValues(Int64.init)
                        row.tally = RustCalc.tally(day.tally)
                        return row
                    })
                },
                zone: zone)
        else { return nil }
        RustMode.used("adding")
        var total = ledger(sum)
        var counted = TokenCountSum()
        for day in ledgers.flatMap(\.days) { _ = counted.add(day.tokens) }
        if !counted.isPartial {
            total.slots = ledgers.flatMap(\.slots).sorted { $0.start < $1.start }
        }
        return total
    }
}
