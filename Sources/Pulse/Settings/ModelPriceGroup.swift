// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// A model's price, on its page in Token spend: the rate its money is worked
/// out at, where that rate comes from, and the user's own in its place
/// (`CustomModelPrices`; 2026-12-02).
///
/// **Set for every raw id behind the name.** One row of the model list can
/// stand for several ids (`swe-2-high` and `swe-2-medium` are both SWE-2), and
/// a price set for the model means all of them. **Restore default** forgets
/// those entries, and the published rate — or none — counts again.
struct ModelPriceGroup: View {
    let model: ModelSpendSummary
    /// Reads the ledgers again, so the page's money follows the new price.
    let changed: () -> Void

    @State private var published: [String: ModelPrice]?
    @State private var custom = CustomModelPrices.load()
    @State private var editing = false
    @State private var input = ""
    @State private var output = ""
    @State private var cacheRead = ""
    @State private var cacheWrite = ""

    private var ids: [String] { model.rawIDs.sorted() }

    /// The user's price for the model, where every id behind it has one.
    private var userPrice: CustomModelPrice? {
        let prices = ids.compactMap { custom[$0] }
        return prices.count == ids.count ? prices.first : nil
    }

    /// The rate the model is priced at without the user's, as the readers
    /// find it: first-party, then the plan vendor of an agent that sent work
    /// to it (OpenCode Go, Kilo, Cline Pass, Command Code), then the maker's
    /// page.
    private var defaultRate: (price: ModelPrice, source: ModelPrices.DefaultSource)? {
        guard let published else { return nil }
        // A vendor's lookup tries first-party rates before its own, so
        // asking with each vendor first, then with none, is the readers' order.
        let vendors: [String?] = model.agents.compactMap(\.agent.priceVendor) + [nil]
        for vendor in vendors {
            for id in ids {
                if let rate = ModelPrices.defaultPrice(for: id, in: published, vendor: vendor) { return rate }
            }
        }
        return nil
    }

    var body: some View {
        SettingsGroup(String.localized("Price")) {
            // The rates on a line of their own under the title, so the two
            // buttons never squeeze them.
            SettingsRow(
                String.localized("Per million tokens"),
                subtitle: (userPrice ?? defaultRate.map { CustomModelPrice($0.price) })
                    .map { "\(Self.rates($0))\n\(source)" } ?? source,
                symbol: .currencyDollar
            ) {
                HStack(spacing: 8) {
                    if !editing {
                        Button(userPrice == nil && defaultRate == nil
                               ? String.localized("Set a price…") : String.localized("Change…")) { beginEditing() }
                            .disabled(ids.isEmpty)
                    }
                    if userPrice != nil, !editing {
                        Button(String.localized("Restore default")) {
                            CustomModelPrices.set(nil, for: ids)
                            custom = CustomModelPrices.load()
                            changed()
                        }
                    }
                }
            }

            if editing {
                field(String.localized("Input"), $input, required: true)
                field(String.localized("Output"), $output, required: true)
                field(String.localized("Cached"), $cacheRead, required: false)
                field(String.localized("Cache write"), $cacheWrite, required: false)
                SettingsRowDivider()
                SettingsRow(
                    String.localized("US dollars per million tokens. A cache rate left empty is charged at the input rate.")
                ) {
                    HStack(spacing: 8) {
                        Button(String.localized("Cancel")) { editing = false }
                        Button(String.localized("Save")) { save() }
                            .keyboardShortcut(.defaultAction)
                            .disabled(entered == nil)
                    }
                }
            }
        }
        // Save answers Return, which it must not from a page out of sight.
        .onPageLeft { editing = false }
        .pageTask { published = await ModelPrices.shared.publishedPrices() }
        .onReceive(NotificationCenter.default.publisher(for: CustomModelPrices.changed)) { _ in
            custom = CustomModelPrices.load()
        }
    }

    private var source: String {
        if userPrice != nil { return String.localized("Set by you. Every amount for this model uses it.") }
        switch defaultRate?.source {
        case .modelsDev: return String.localized("The published rate, from models.dev.")
        case .makerPage: return String.localized("The rate on the maker's own price page.")
        case nil:
            return published == nil
                ? String.localized("Reading prices…")
                : String.localized("No published price, so its tokens are counted without money. Set one to price them.")
        }
    }

    private func field(_ title: String, _ text: Binding<String>, required: Bool) -> some View {
        Group {
            SettingsRowDivider()
            SettingsRow(title, subtitle: required ? nil : String.localized("Optional")) {
                TextField("", text: text, prompt: Text(verbatim: required ? "0" : ""))
                    .textFieldStyle(.roundedBorder)
                    .multilineTextAlignment(.trailing)
                    .monospacedDigit()
                    .frame(width: 110)
                    .onSubmit { save() }
            }
        }
    }

    private func beginEditing() {
        let start = userPrice ?? defaultRate.map { CustomModelPrice($0.price) }
        input = start.map { Self.number($0.input) } ?? ""
        output = start.map { Self.number($0.output) } ?? ""
        cacheRead = start?.cacheRead.map(Self.number) ?? ""
        cacheWrite = start?.cacheWrite.map(Self.number) ?? ""
        editing = true
    }

    /// The fields as a price, or nil while one is not a number.
    private var entered: CustomModelPrice? {
        func value(_ text: String) -> Double?? {
            let trimmed = text.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: ".")
            if trimmed.isEmpty { return .some(nil) }
            guard let number = Double(trimmed.hasPrefix("$") ? String(trimmed.dropFirst()) : trimmed) else { return nil }
            return .some(number)
        }
        guard case let input?? = value(input), case let output?? = value(output),
              let cacheRead = value(cacheRead), let cacheWrite = value(cacheWrite)
        else { return nil }
        let price = CustomModelPrice(input: input, output: output, cacheRead: cacheRead, cacheWrite: cacheWrite)
        return price.isValid ? price : nil
    }

    private func save() {
        guard let price = entered else { return }
        CustomModelPrices.set(price, for: ids)
        custom = CustomModelPrices.load()
        editing = false
        changed()
    }

    static func number(_ value: Double) -> String {
        value.formatted(.number.precision(.fractionLength(0...4)).grouping(.never).locale(Locale(identifier: "en_US_POSIX")))
    }

    /// "Input $3 · Output $15 · Cached $0.3".
    static func rates(_ price: CustomModelPrice) -> String {
        var parts = [
            "\(String.localized("Input")) $\(number(price.input))",
            "\(String.localized("Output")) $\(number(price.output))",
        ]
        if let read = price.cacheRead { parts.append("\(String.localized("Cached")) $\(number(read))") }
        if let write = price.cacheWrite { parts.append("\(String.localized("Cache write")) $\(number(write))") }
        return parts.joined(separator: " · ")
    }
}

/// Every price the user set, on the combined Token spend page, each with its
/// own **Restore default** and one for all of them.
struct CustomPricesGroup: View {
    let changed: () -> Void
    @State private var custom = CustomModelPrices.load()

    var body: some View {
        Group {
            if !custom.isEmpty {
                SettingsGroup(String.localized("Prices you set")) {
                    ForEach(Array(custom.keys.sorted().enumerated()), id: \.element) { index, id in
                        if index > 0 { SettingsRowDivider() }
                        SettingsRow(id, subtitle: custom[id].map(ModelPriceGroup.rates), symbol: .currencyDollar) {
                            Button(String.localized("Restore default")) {
                                CustomModelPrices.set(nil, for: [id])
                                custom = CustomModelPrices.load()
                                changed()
                            }
                        }
                    }
                    if custom.count > 1 {
                        SettingsRowDivider()
                        SettingsRow(String.localized("Restore every default")) {
                            Button(String.localized("Restore all")) {
                                CustomModelPrices.removeAll()
                                custom = [:]
                                changed()
                            }
                        }
                    }
                }
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: CustomModelPrices.changed)) { _ in
            custom = CustomModelPrices.load()
        }
    }
}
