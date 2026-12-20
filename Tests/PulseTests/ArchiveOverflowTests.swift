import Foundation
import Testing
@testable import Pulse

/// Overflowing token sums in agent records and kept archive marks. Every
/// fixture here is synthetic; no user log or real service is read.
@Suite("Agent record and archive token overflow")
struct ArchiveOverflowTests {
    private let at = Date(timeIntervalSince1970: 1_780_000_000)
    private let prices = [
        "m": ModelPrice(input: 1, output: 1, cacheRead: nil, cacheWrite: nil, name: "M")
    ]

    @Test("Version 17 preserves mixed days for agents whose individual row format did not change")
    func archiveReaderUpgrade() throws {
        let directory = URL.temporaryDirectory.appending(path: "pulse-archive-\(UUID())")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        var archive = AgentArchive()
        archive.readings = 16
        for agent in [SpendAgent.workBuddy, .grok] {
            archive.save(for: agent, directory: directory)
            let loaded = try #require(AgentArchive.load(for: agent, directory: directory))
            #expect(loaded.readings == (agent == .grok ? 16 : 17))
        }
    }

    @Test("Each context band consumes its own share of the reported kinds and replies")
    func disjointBands() {
        var tally = TokenTally(input: 12, repliesWithoutCacheFields: 2, contextBands: [
            128_000: TokenTally(input: 7, repliesWithoutCacheFields: 1),
            200_000: TokenTally(input: 5, repliesWithoutCacheFields: 1)
        ])
        #expect(tally.hasValidSubsets)
        tally.repliesWithoutCacheFields = 1
        #expect(!tally.hasValidSubsets)
        tally.repliesWithoutCacheFields = 2
        tally.input = 11
        #expect(!tally.hasValidSubsets)
    }

    @Test("A record that would overflow the running total is skipped whole")
    func recordTotalOverflowSkipsWhole() {
        let huge = 5_000_000_000_000_000_000
        let ledger = AgentUsageLedger.build(
            [
                AgentUsageRecord(
                    timestamp: at, model: "m", tally: TokenTally(input: huge),
                    sessionID: "a", deduplicationID: "one"
                ),
                // Fits on its own, but adding it to the accepted total would
                // pass Int.max. It must not reach a session, slot or day.
                AgentUsageRecord(
                    timestamp: at, model: "m", tally: TokenTally(input: huge),
                    sessionID: "b", deduplicationID: "two"
                ),
                AgentUsageRecord(
                    timestamp: at, model: "m", tally: TokenTally(input: 5),
                    sessionID: "c", deduplicationID: "three", unclassifiedTokens: 7
                ),
            ],
            prices: prices, namespace: "x"
        )

        let expected = huge + 12
        #expect(ledger.days.count == 1)
        #expect(ledger.days.first?.tokens == expected)
        #expect(ledger.days.first?.models["m"] == expected)
        #expect(ledger.slots.reduce(0) { $0 + $1.tokens } == expected)
        #expect(ledger.sessions.map(\.id).sorted() == ["x#a", "x#c"])
        #expect(ledger.sessions.first { $0.id == "x#a" }?.tokens == huge)
        #expect(ledger.sessions.first { $0.id == "x#c" }?.tokens == 12)
    }

    @Test("Negative or overflowing extra tally fields skip the record whole")
    func extraTallyFieldsSkipWhole() {
        let negativeExtra = AgentUsageRecord(
            timestamp: at, model: "m",
            tally: TokenTally(input: 10, repliesWithoutCacheFields: -1),
            sessionID: "bad1", deduplicationID: "dup"
        )
        // The skipped record did not consume the deduplication id, so this
        // valid record with the same id is kept.
        let valid = AgentUsageRecord(
            timestamp: at, model: "m", tally: TokenTally(input: 7),
            sessionID: "good", deduplicationID: "dup"
        )
        let negativeBand = AgentUsageRecord(
            timestamp: at, model: "m",
            tally: TokenTally(input: 20, contextBands: [128_000: TokenTally(input: -1)]),
            sessionID: "bad2", deduplicationID: "band"
        )

        let ledger = AgentUsageLedger.build(
            [negativeExtra, valid, negativeBand], prices: prices, namespace: "x"
        )
        #expect(ledger.days.first?.tokens == 7)
        #expect(ledger.slots.reduce(0) { $0 + $1.tokens } == 7)
        #expect(ledger.sessions.map(\.id) == ["x#good"])
        #expect(ledger.days.first?.modelUnclassifiedTokens.isEmpty == true)

        let huge = 5_000_000_000_000_000_000
        let first = AgentUsageRecord(
            timestamp: at, model: "m",
            tally: TokenTally(input: 1, repliesWithoutCacheFields: Int.max),
            sessionID: "first", deduplicationID: "first"
        )
        let overflowingExtra = AgentUsageRecord(
            timestamp: at, model: "m",
            tally: TokenTally(input: 10, repliesWithoutCacheFields: 1),
            sessionID: "second", deduplicationID: "second"
        )
        // Context bands repeat tokens already counted. They do not add to
        // the unrelated count of replies lacking cache fields.
        let validBand = AgentUsageRecord(
            timestamp: at, model: "m",
            tally: TokenTally(input: huge, contextBands: [128_000: TokenTally(input: 1)]),
            sessionID: "third", deduplicationID: "third"
        )

        let bounded = AgentUsageLedger.build(
            [first, overflowingExtra, validBand], prices: prices, namespace: "x"
        )
        #expect(bounded.days.first?.tokens == huge + 1)
        #expect(bounded.slots.reduce(0) { $0 + $1.tokens } == huge + 1)
        #expect(bounded.days.first?.tally.repliesWithoutCacheFields == Int.max)
        #expect(bounded.sessions.map(\.id).sorted() == ["x#first", "x#third"])
    }

    @Test("Archive merge clamps overflowing day and room additions")
    func archiveMergeClampsOverflow() {
        var archive = AgentArchive()
        let slot = AgentArchive.slotKey(for: at)
        let day = AgentArchive.dayKey(for: at)
        archive.slots = [slot: ["m": TokenTally(input: Int.max)]]
        archive.dayUnclassified = [day: ["u": 5]]

        let merged = archive.merged(into: .empty, prices: [:])

        #expect(merged.days.count == 1)
        #expect(merged.days.first?.tokens == Int.max)
        #expect(merged.days.first?.unpricedTokens == Int.max)
        #expect(merged.hasPartialCounts)
        #expect(merged.days.first?.models == ["m": Int.max])
        #expect(merged.slots.isEmpty)
    }

    @Test("Archive merge keeps the partial flag raised by an overflowing pricing pass")
    func archiveMergePreservesPartialFlag() {
        let calendar = Calendar.current
        let dayStart = calendar.startOfDay(for: at)
        let first = dayStart.addingTimeInterval(10 * 3600)
        let second = first.addingTimeInterval(15 * 60)
        let huge = 5_000_000_000_000_000_000

        var archive = AgentArchive()
        archive.slots = [
            AgentArchive.slotKey(for: first): ["m": TokenTally(input: huge)],
            AgentArchive.slotKey(for: second): ["m": TokenTally(input: huge)],
        ]

        let merged = archive.merged(into: .empty, prices: prices, calendar: calendar)

        #expect(merged.hasPartialCounts)
        #expect(merged.days.first?.tokens == huge)
        #expect(merged.slots.allSatisfy { $0.tokens >= 0 && $0.tokens <= Int.max })
    }

    @Test("Archive marks tolerate sums that overflow across models and slots")
    func archiveMarksOverflow() {
        let calendar = Calendar.current
        let dayStart = calendar.startOfDay(for: at)
        let huge = 5_000_000_000_000_000_000
        let slot = UsageLedger.Slot(
            start: at, tokens: Int.max, cost: 0, unpricedTokens: Int.max,
            models: ["a": TokenTally(input: huge), "b": TokenTally(input: huge)]
        )
        let ledger = UsageLedger(
            days: [
                LedgerDay(
                    date: dayStart, tokens: Int.max, cost: 0, unpricedTokens: Int.max,
                    models: ["a": huge, "b": huge],
                    tally: TokenTally(input: Int.max),
                    modelTallies: ["a": TokenTally(input: huge), "b": TokenTally(input: huge)]
                )
            ],
            earliest: dayStart,
            unpricedModels: ["a", "b"],
            modelNames: [:],
            slots: [slot]
        )

        var archive = AgentArchive()
        let changed = archive.absorb(ledger)
        #expect(changed)
        let merged = archive.merged(into: ledger, prices: [:], calendar: calendar)
        #expect(merged.days == ledger.days)
        #expect(merged.slots == ledger.slots)

        // Two entries for one quarter-hour add up past Int.max in slotExtra.
        let bare = UsageLedger.Slot(start: at, tokens: Int.max, cost: 0)
        let bareLedger = UsageLedger(
            days: [], earliest: nil, unpricedModels: [], modelNames: [:], slots: [bare, bare]
        )
        var bareArchive = AgentArchive()
        let saved = bareArchive.absorb(bareLedger)
        #expect(saved)
        #expect(bareArchive.slotExtra[AgentArchive.slotKey(for: at)] == Int.max)
    }

    @Test("A tally beyond a negative stored counterpart does not trap")
    func beyondNegativeStoredTallyDoesNotTrap() {
        let more = TokenTally(input: Int.max).beyond(TokenTally(input: -1))
        #expect(more.input == Int.max)
        #expect(more.total == Int.max)
    }

    @Test("Kept sessions fold duplicate day and slot entries without trapping")
    func keptSessionBucketsOverflow() {
        let calendar = Calendar.current
        let dayStart = calendar.startOfDay(for: at)
        let huge = 5_000_000_000_000_000_000
        let stored = AgentCache.StoredSession(
            id: "s", name: "s", title: nil, project: nil,
            start: dayStart.addingTimeInterval(3600),
            end: dayStart.addingTimeInterval(7200),
            tokens: huge, cost: 0, unpricedTokens: huge,
            slots: [],
            days: [
                .init(date: dayStart, tokens: huge, cost: 0, unpricedTokens: 0),
                .init(date: dayStart, tokens: huge, cost: 0, unpricedTokens: 0),
            ]
        )

        var archive = AgentArchive()
        archive.dayUnclassified = [AgentArchive.dayKey(for: dayStart): ["u": Int.max]]
        archive.sessions = ["s": stored]
        let merged = archive.merged(into: .empty, prices: [:], calendar: calendar)
        #expect(merged.sessions.isEmpty)
        #expect(merged.days.first?.tokens == Int.max)

        let slotSession = AgentCache.StoredSession(
            id: "slots", name: "slots", title: nil, project: nil,
            start: dayStart.addingTimeInterval(3600),
            end: dayStart.addingTimeInterval(7200),
            tokens: huge, cost: 0, unpricedTokens: huge,
            slots: [
                .init(
                    start: dayStart.addingTimeInterval(3600), tokens: huge, cost: 0,
                    unpricedTokens: 0, models: [:], modelCosts: [:]
                ),
                .init(
                    start: dayStart.addingTimeInterval(3660), tokens: huge, cost: 0,
                    unpricedTokens: 0, models: [:], modelCosts: [:]
                ),
            ],
            days: []
        )
        var slotArchive = AgentArchive()
        slotArchive.dayUnclassified = [AgentArchive.dayKey(for: dayStart): ["u": Int.max]]
        slotArchive.sessions = ["slots": slotSession]
        let slotMerged = slotArchive.merged(into: .empty, prices: [:], calendar: calendar)
        #expect(slotMerged.sessions.isEmpty)
    }
}
