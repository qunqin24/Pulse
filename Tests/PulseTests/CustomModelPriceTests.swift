import Foundation
import Testing
@testable import Pulse

/// Prices the user set win over every published rate, keep the model's name,
/// and go away again on Restore default.
@Suite("Custom model prices")
struct CustomModelPriceTests {
    private static func defaults() -> (UserDefaults, String) {
        let suite = "CustomModelPriceTests-\(UUID().uuidString)"
        return (UserDefaults(suiteName: suite)!, suite)
    }

    private static let listed = ModelPrice(input: 1, output: 2, cacheRead: 0.1, cacheWrite: nil, name: "Model X")

    @Test("Set, change, restore one, restore all")
    func lifecycle() {
        let (defaults, suite) = Self.defaults()
        defer { defaults.removePersistentDomain(forName: suite) }
        let price = CustomModelPrice(input: 4, output: 8)
        CustomModelPrices.set(price, for: ["a", "b"], in: defaults)
        #expect(CustomModelPrices.load(defaults) == ["a": price, "b": price])

        CustomModelPrices.set(nil, for: ["a"], in: defaults)
        #expect(CustomModelPrices.load(defaults) == ["b": price])

        CustomModelPrices.removeAll(in: defaults)
        #expect(CustomModelPrices.load(defaults).isEmpty)
        #expect(defaults.object(forKey: CustomModelPrices.defaultsKey) == nil)

        // A rate no price can have is not kept, and does not erase one.
        CustomModelPrices.set(price, for: ["c"], in: defaults)
        CustomModelPrices.set(CustomModelPrice(input: -1, output: 2), for: ["c", "d"], in: defaults)
        #expect(CustomModelPrices.load(defaults) == ["c": price])
    }

    @Test("A price you set wins over models.dev and the maker's page, and keeps the name")
    func winsAndKeepsName() {
        let mine = CustomModelPrice(input: 9, output: 9, cacheRead: nil, cacheWrite: 1)
        let table = CustomModelPrices.applying(["model-x": mine, "swe-2": mine, "unknown-y": mine], to: ["model-x": Self.listed])

        #expect(ModelPrices.price(for: "model-x", in: table) == ModelPrice(input: 9, output: 9, cacheRead: nil, cacheWrite: 1, name: "Model X"))
        // Through the effort alias, as a published rate would be found.
        #expect(ModelPrices.price(for: "swe-2-high", in: table)?.input == 9)
        #expect(ModelPrices.price(for: "swe-2-high", in: table)?.name == "SWE-2")
        // A model nobody publishes is priced, under its own id.
        #expect(ModelPrices.price(for: "unknown-y", in: table)?.output == 9)
        #expect(ModelPrices.price(for: "unknown-y", in: table)?.name == nil)
    }

    @Test("The table handed to readers carries the prices; the published one does not")
    func actorTables() async {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let prices = ModelPrices(
            cacheDirectory: directory,
            download: { ["model-x": Self.listed] },
            custom: { ["model-x": CustomModelPrice(input: 5, output: 5)] }
        )
        #expect(await prices.prices()["model-x"]?.input == 5)
        #expect(await prices.publishedPrices()["model-x"] == Self.listed)
    }

    @Test("Where a default rate comes from")
    func defaultSource() {
        #expect(ModelPrices.defaultPrice(for: "model-x", in: ["model-x": Self.listed])?.source == .modelsDev)
        #expect(ModelPrices.defaultPrice(for: "swe-2-high", in: [:])?.source == .makerPage)
        #expect(ModelPrices.defaultPrice(for: "unknown-y", in: [:]) == nil)
    }

    @Test("A changed set reads as changed")
    func signature() {
        let (defaults, suite) = Self.defaults()
        defer { defaults.removePersistentDomain(forName: suite) }
        let before = CustomModelPrices.signature(defaults)
        CustomModelPrices.set(CustomModelPrice(input: 1, output: 1), for: ["a"], in: defaults)
        #expect(CustomModelPrices.signature(defaults) != before)
    }
}
