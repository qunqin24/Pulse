import Foundation
import Testing
@testable import Pulse

/// A limit only some models draw on is priced from those models' own money
/// (Antigravity's Gemini and Claude-and-GPT groups), never from everything
/// spent in the window.
@Suite("Scoped budget estimate")
struct ScopedBudgetEstimateTests {
    private static let start = Date(timeIntervalSince1970: 1_790_000_000)
    private static let quarter: TimeInterval = 15 * 60

    private static func slot(_ offset: Int, _ costs: [String: Double], detail: Bool = true) -> UsageLedger.Slot {
        var slot = UsageLedger.Slot(start: start.addingTimeInterval(Double(offset) * quarter),
                                    tokens: 100, cost: costs.values.reduce(0, +))
        if detail {
            slot.models = costs.mapValues { _ in TokenTally(input: 100) }
            slot.modelCosts = costs
        }
        return slot
    }

    private static func ledger(_ slots: [UsageLedger.Slot]) -> UsageLedger {
        UsageLedger(days: [], earliest: nil, unpricedModels: [], modelNames: [:], slots: slots)
    }

    private static func window(_ id: String, scope: String?, used: Double) -> UsageWindow {
        UsageWindow(id: id, kind: .fiveHour, scope: scope, usedFraction: used,
                    windowSeconds: 5 * 3600, resetsAt: start.addingTimeInterval(5 * 3600))
    }

    private static let read = start.addingTimeInterval(4 * quarter)

    @Test("Only the group's own models count toward its value")
    func groupsOwnMoney() {
        let ledger = Self.ledger([
            Self.slot(0, ["gemini-4-hydrogen": 2, "claude-sonnet-5": 8]),
            Self.slot(1, ["gemini-4-neon": 1, "gpt-5.6-sol": 3]),
        ])
        let gemini = Self.window("gemini-5h", scope: "Gemini", used: 0.3)
        let thirdParty = Self.window("3p-5h", scope: "Claude and GPT", used: 0.5)
        let filters = BudgetEstimator.modelFilters(for: ProviderUsage(
            account: AccountKey(.antigravity), windows: [gemini, thirdParty], observedAt: Self.read, state: .live,
            plan: nil, creditBalance: nil))

        let g = BudgetEstimator.estimate(for: gemini, ledger: ledger, observedAt: Self.read,
                                         models: filters["gemini-5h"], now: Self.read)
        #expect(abs((g?.spent ?? 0) - 3) < 1e-9)
        #expect(abs((g?.full ?? 0) - 10) < 1e-9)

        let t = BudgetEstimator.estimate(for: thirdParty, ledger: ledger, observedAt: Self.read,
                                         models: filters["3p-5h"], now: Self.read)
        #expect(abs((t?.spent ?? 0) - 11) < 1e-9)
    }

    @Test("A scoped limit with no known models, or slots without per-model detail, is not estimated")
    func withheld() {
        let gemini = Self.window("gemini-5h", scope: "Gemini", used: 0.3)
        let ledger = Self.ledger([Self.slot(0, ["gemini-4-hydrogen": 5])])
        #expect(BudgetEstimator.estimate(for: gemini, ledger: ledger, observedAt: Self.read, now: Self.read) == nil)

        let filter = BudgetEstimator.modelFilter(for: gemini, provider: .antigravity, siblings: [gemini])
        let old = Self.ledger([Self.slot(0, ["gemini-4-hydrogen": 5], detail: false)])
        #expect(BudgetEstimator.estimate(for: gemini, ledger: old, observedAt: Self.read, models: filter, now: Self.read) == nil)
        // Not Antigravity: a scope says nothing about which models it covers.
        #expect(BudgetEstimator.modelFilter(for: gemini, provider: .claudeCode, siblings: [gemini]) == nil)
    }

    @Test("Argon is its own allowance only where the plan reports one")
    func argon() {
        let gemini = Self.window("gemini-weekly", scope: "Gemini", used: 0.3)
        let argon = Self.window("gemini-argon-wtu-weekly", scope: "Gemini 4 Argon", used: 0.3)

        let apart = BudgetEstimator.modelFilter(for: gemini, provider: .antigravity, siblings: [gemini, argon])
        #expect(apart?.accepts("gemini-4-hydrogen") == true)
        #expect(apart?.accepts("gemini-4-argon-trial") == false)
        #expect(BudgetEstimator.modelFilter(for: argon, provider: .antigravity, siblings: [gemini, argon])?
            .accepts("gemini-4-argon-trial") == true)

        let folded = BudgetEstimator.modelFilter(for: gemini, provider: .antigravity, siblings: [gemini])
        #expect(folded?.accepts("gemini-4-argon-trial") == true)

        let thirdParty = BudgetEstimator.modelFilter(
            for: Self.window("3p-weekly", scope: "Claude and GPT", used: 0.3), provider: .antigravity, siblings: [])
        #expect(thirdParty?.accepts("claude-opus-5") == true)
        #expect(thirdParty?.accepts("Gemini-4-Neon") == false)
    }

    @Test("Pricing keeps each model's money in its quarter-hour")
    func pricedSlotsKeepModelMoney() {
        let price = ModelPrice(input: 1, output: 1, cacheRead: nil, cacheWrite: nil, name: nil)
        let key = UsageLedgerReader.slotKey(for: Self.start)
        let ledger = UsageLedgerReader.price(
            [key: ["gemini-4-neon": TokenTally(input: 1_000_000), "claude-x": TokenTally(input: 2_000_000), "mystery": TokenTally(input: 5)]],
            with: ["gemini-4-neon": price, "claude-x": price])
        #expect(ledger.slots.first?.modelCosts == ["gemini-4-neon": 1, "claude-x": 2])
    }
}
