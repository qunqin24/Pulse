import Foundation
import Testing
@testable import Pulse

/// A rate published only on its maker's own page (#105): consulted last,
/// never stored, the list rate with its source.
@Suite("Published-elsewhere prices")
struct PublishedPriceTests {
    private static let swe2 = ModelPrice(input: 3, output: 15, cacheRead: 0.3, cacheWrite: 0, name: "SWE-2")

    @Test("SWE-2 is priced at Devin's list rate, under the spellings Devin writes")
    func swe2() {
        for id in ["swe-2", "swe-2-medium", "swe-2-high", "swe-2-max", "SWE-2"] {
            #expect(ModelPrices.price(for: id, in: [:]) == Self.swe2, "\(id)")
        }
        var lookup = ModelPriceLookup([:])
        #expect(lookup.price(for: "swe-2-high") == Self.swe2)
    }

    @Test("SWE-2.1 has its own list rate, and is never priced as SWE-2")
    func swe21() {
        let swe21 = ModelPrice(input: 2, output: 10, cacheRead: 0.2, cacheWrite: 0, name: "SWE-2.1")
        for id in ["swe-2.1", "swe-2-1", "swe-2-1-low", "swe-2-1-medium", "swe-2-1-high", "swe-2-1-xhigh", "swe-2-1-max"] {
            #expect(ModelPrices.price(for: id, in: [:]) == swe21, "\(id)")
        }
        // Ultrafast is the same model at its own rate, never SWE-2.1's.
        let ultrafast = ModelPrice(input: 5, output: 25, cacheRead: 0.5, cacheWrite: 0, name: "SWE-2.1 Ultrafast")
        for id in ["swe-2-1-lightning", "swe-2-1-low-lightning", "swe-2-1-medium-lightning", "swe-2-1-high-lightning",
                   "swe-2-1-xhigh-lightning", "swe-2-1-max-lightning"] {
            #expect(ModelPrices.price(for: id, in: [:]) == ultrafast, "\(id)")
        }
    }

    @Test("SWE-2 Flash, SWE-1.6 and SWE-1.7 at their listed rates; unlisted ids stay unpriced")
    func otherCognitionModels() {
        for id in ["swe-2-flash-medium", "swe-2-flash-high", "swe-2-flash-max"] {
            #expect(ModelPrices.price(for: id, in: [:])?.name == "SWE-2 Flash", "\(id)")
        }
        #expect(ModelPrices.price(for: "swe-2-flash-high", in: [:])?.cacheWrite == 0.125)
        #expect(ModelPrices.price(for: "swe-1-6", in: [:])?.name == "SWE-1.6")
        #expect(ModelPrices.price(for: "swe-1-7", in: [:])?.name == "SWE-1.7")
        #expect(ModelPrices.price(for: "swe-1-7-medium", in: [:])?.name == "SWE-1.7")
        #expect(ModelPrices.price(for: "swe-1-6-slow", in: [:]) == nil)
        #expect(ModelPrices.price(for: "adaptive", in: [:]) == nil)
    }

    @Test("Any models.dev rate wins over it, first-party or vendor")
    func modelsDevWins() {
        let listed = ModelPrice(input: 1, output: 2, cacheRead: nil, cacheWrite: nil, name: "SWE-2 (models.dev)")
        #expect(ModelPrices.price(for: "swe-2-high", in: ["swe-2": listed]) == listed)
        let vendorKey = ModelPrices.vendorKey("opencode-go", "swe-2")
        #expect(ModelPrices.price(for: "swe-2", in: [vendorKey: listed], vendor: "opencode-go") == listed)
    }

    @Test("It is never part of the table read from models.dev")
    func neverStored() throws {
        let document: [String: Any] = [
            "anthropic": ["models": ["claude-x": ["name": "Claude X", "cost": ["input": 1, "output": 5]]]],
        ]
        let table = try #require(ModelPrices.table(from: document))
        #expect(table["claude-x"] != nil)
        #expect(table["swe-2"] == nil)
        #expect(table.values.contains(Self.swe2) == false)
    }
}
