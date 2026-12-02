// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// A model's rates as the user set them, in US dollars per million tokens.
/// A cache rate left out falls back to the input rate, as a published one does.
struct CustomModelPrice: Codable, Equatable, Sendable {
    var input: Double
    var output: Double
    var cacheRead: Double? = nil
    var cacheWrite: Double? = nil

    init(input: Double, output: Double, cacheRead: Double? = nil, cacheWrite: Double? = nil) {
        self.input = input
        self.output = output
        self.cacheRead = cacheRead
        self.cacheWrite = cacheWrite
    }

    init(_ price: ModelPrice) {
        self.init(input: price.input, output: price.output, cacheRead: price.cacheRead, cacheWrite: price.cacheWrite)
    }

    /// Rates no price can have: negative, or not a number.
    var isValid: Bool {
        [input, output, cacheRead ?? 0, cacheWrite ?? 0].allSatisfy { $0.isFinite && $0 >= 0 }
    }
}

/// Prices the user set for models, by raw model id (Settings › Token spend,
/// a model's page; 2026-12-02).
///
/// **They win over every published rate**, models.dev's and a maker's own
/// (`ModelPrices.published`): the user set them on purpose, for a model with
/// no public price or a rate their plan really pays. They are added to the
/// table `ModelPrices.prices()` hands out, under the raw ids, so the exact
/// lookup finds them first; the downloaded table and its cache are never
/// changed, which is what makes **Restore default** a matter of forgetting
/// the entry. A changed price moves the table and so every ledger's price
/// stamp, and the ledgers are read again.
enum CustomModelPrices {
    static let defaultsKey = "settings.customModelPrices"
    /// Posted on the main queue after a change, for views that keep ledgers.
    static let changed = Notification.Name("PulseCustomModelPricesChanged")

    static func load(_ defaults: UserDefaults = .standard) -> [String: CustomModelPrice] {
        guard let data = defaults.data(forKey: defaultsKey),
              let prices = try? JSONDecoder().decode([String: CustomModelPrice].self, from: data)
        else { return [:] }
        return prices.filter { !$0.key.isEmpty && $0.value.isValid }
    }

    /// Sets one price for every raw id behind a model, or forgets them with
    /// nil — the model's **Restore default**. A price no model can have
    /// changes nothing: it is not taken as a request to forget.
    static func set(_ price: CustomModelPrice?, for ids: [String], in defaults: UserDefaults = .standard) {
        if let price, !price.isValid { return }
        var prices = load(defaults)
        for id in ids where !id.isEmpty { prices[id] = price }
        store(prices, in: defaults)
    }

    /// The prices as one string, for telling a changed set from the same one.
    static func signature(_ defaults: UserDefaults = .standard) -> String {
        load(defaults).sorted { $0.key < $1.key }.map { id, price in
            "\(id)=\(price.input),\(price.output),\(price.cacheRead.map { "\($0)" } ?? "-"),\(price.cacheWrite.map { "\($0)" } ?? "-")"
        }.joined(separator: ";")
    }

    /// Forgets every price the user set.
    static func removeAll(in defaults: UserDefaults = .standard) {
        store([:], in: defaults)
    }

    private static func store(_ prices: [String: CustomModelPrice], in defaults: UserDefaults) {
        if prices.isEmpty {
            defaults.removeObject(forKey: defaultsKey)
        } else if let data = try? JSONEncoder().encode(prices) {
            defaults.set(data, forKey: defaultsKey)
        }
        DispatchQueue.main.async { NotificationCenter.default.post(name: changed, object: nil) }
    }

    /// `table` with the user's prices laid over it. Each keeps the name the
    /// published rate gives the id, so a model priced by hand stays in the
    /// same row it was in.
    static func applying(_ custom: [String: CustomModelPrice], to table: [String: ModelPrice]) -> [String: ModelPrice] {
        guard !custom.isEmpty else { return table }
        var result = table
        for (id, price) in custom {
            result[id] = ModelPrice(
                input: price.input, output: price.output,
                cacheRead: price.cacheRead, cacheWrite: price.cacheWrite,
                name: ModelPrices.price(for: id, in: table)?.name
            )
        }
        return result
    }
}
