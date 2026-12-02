import Foundation
import Testing
@testable import Pulse

/// The model list carries each model's money beside its tokens, priced as
/// the ledger priced it, and "—" rather than $0 where nothing had a price.
@Suite("Model list cost")
struct ModelListCostTests {
    @Test("Each model's money is its own; an unpriced model has none")
    func perModel() {
        let now = Date()
        let key = UsageLedgerReader.slotKey(for: now.addingTimeInterval(-3_600))
        let price = ModelPrice(input: 1, output: 2, cacheRead: nil, cacheWrite: nil, name: "Priced")
        let ledger = UsageLedgerReader.price(
            [key: [
                "priced-a": TokenTally(input: 1_000_000, output: 1_000_000),
                "mystery": TokenTally(input: 500),
            ]],
            with: ["priced-a": price]
        )
        let summary = SpendSummary.of([.claudeCode: ledger], overLast: nil, now: now)
        let priced = summary.models.first { $0.name == "Priced" }
        let mystery = summary.models.first { $0.name == "mystery" }
        #expect(priced?.cost.map { abs($0 - 3) < 1e-9 } == true)
        #expect(priced?.unpricedTokens == 0)
        #expect(mystery?.cost == nil)
        #expect(mystery?.unpricedTokens == 500)
    }
}
