// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import os
import PulseRust

/// Forecasts, prices and money from the Rust core. Each value crosses as a
/// record; a `Date` crosses as its own reference seconds.
enum RustCalc {
    static func kind(_ kind: UsageWindow.Kind) -> (name: String, seconds: Int) {
        switch kind {
        case .fiveHour: ("fiveHour", 0)
        case .weekly: ("weekly", 0)
        case .spend: ("spend", 0)
        case .balance: ("balance", 0)
        case .daily: ("daily", 0)
        case .messages: ("messages", 0)
        case .monthly: ("monthly", 0)
        case .topUp: ("topUp", 0)
        case .credits: ("credits", 0)
        case .sharedCredits: ("sharedCredits", 0)
        case .planCredits: ("planCredits", 0)
        case .dedicatedCredits: ("dedicatedCredits", 0)
        case .rewardCredits: ("rewardCredits", 0)
        case .other(let seconds): ("other", seconds)
        }
    }

    static func window(_ window: UsageWindow) -> WindowRecord {
        let kind = kind(window.kind)
        return WindowRecord(
            id: window.id, kind: kind.name, otherSeconds: Int64(kind.seconds), scope: window.scope,
            usedFraction: window.usedFraction, windowSeconds: Int64(window.windowSeconds),
            resetsAt: window.resetsAt?.timeIntervalSinceReferenceDate, reportsLength: window.reportsLength,
            isExhausted: window.isExhausted, reportsExhaustion: window.reportsExhaustion
        )
    }

    // MARK: Forecasts

    static func burnRate(_ window: UsageWindow, observedAt: Date, now: Date) -> BurnRate.Reading? {
        RustMode.used("burnRate")
        return PulseRust.burnRate(
            record: self.window(window), observedAt: observedAt.timeIntervalSinceReferenceDate,
            now: now.timeIntervalSinceReferenceDate
        ).map { BurnRate.Reading(exhaustsBeforeReset: $0.exhaustsBeforeReset, timeToExhaustion: $0.timeToExhaustion) }
    }

    static func modelFilter(for window: UsageWindow, provider: Provider, siblings: [UsageWindow]) -> ModelFilter? {
        RustMode.used("modelFilter")
        return PulseRust.modelFilter(
            provider: provider.rawValue, record: self.window(window), siblingIds: siblings.map(\.id)
        ).map {
            ModelFilter(prefixes: $0.prefixes, excludedPrefixes: $0.excludedPrefixes,
                        excludedWords: $0.excludedWords, word: $0.word)
        }
    }

    static func estimate(
        for window: UsageWindow, ledger: UsageLedger, observedAt: Date?, models: ModelFilter?, now: Date
    ) -> BudgetEstimate? {
        RustMode.used("budgetEstimate")
        // The first slot says how far back the logs reach; only those the
        // window touches are added up.
        var slots: [UsageLedger.Slot] = []
        if let first = ledger.slots.first {
            slots.append(first)
            if let resets = window.resetsAt {
                let opened = resets.addingTimeInterval(-Double(window.windowSeconds))
                let read = min(observedAt ?? now, now)
                slots += ledger.slots.dropFirst().filter {
                    $0.start < read && $0.start.addingTimeInterval(15 * 60) > opened
                }
            }
        }
        return budgetEstimate(
            record: self.window(window),
            slots: slots.map {
                BudgetSlotRecord(
                    start: $0.start.timeIntervalSinceReferenceDate, tokens: Int64($0.tokens), cost: $0.cost,
                    unpricedTokens: Int64($0.unpricedTokens), hasModels: !$0.models.isEmpty, modelCosts: $0.modelCosts
                )
            },
            observedAt: observedAt?.timeIntervalSinceReferenceDate,
            filter: models.map {
                ModelFilterRecord(prefixes: $0.prefixes, excludedPrefixes: $0.excludedPrefixes,
                                  excludedWords: $0.excludedWords, word: $0.word)
            },
            now: now.timeIntervalSinceReferenceDate
        ).map { BudgetEstimate(full: $0.full, remaining: $0.remaining, spent: $0.spent) }
    }

    static func balanceWindow(
        balance: Double, currency: String, basis: BalanceBasis, budget: Double?, peak: Double, isExhausted: Bool
    ) -> UsageWindow? {
        RustMode.used("balanceWindow")
        let name = switch basis {
        case .sinceTopUp: "sinceTopUp"
        case .budget: "budget"
        case .balanceOnly: "balanceOnly"
        }
        guard let measured = PulseRust.balanceWindow(
            balance: balance, currency: currency, basis: name, budget: budget, peak: peak, isExhausted: isExhausted
        ) else { return nil }
        var window = UsageWindow(
            id: "balance", kind: .balance, scope: nil, usedFraction: measured.usedFraction,
            windowSeconds: 30 * 86_400, resetsAt: nil, reportsLength: false,
            estimate: measured.estimate == "sinceTopUp" ? .sinceTopUp : .yourBudget, isExhausted: isExhausted
        )
        window.balanceDenominator = .init(amount: measured.denominator, currency: currency)
        return window
    }

    static func balanceMark(
        _ mark: DeepSeekBaseline.Mark?, seeing balance: Double, at now: Date
    ) -> DeepSeekBaseline.Mark? {
        RustMode.used("balanceMark")
        return PulseRust.balanceMark(
            previous: mark.map { BalanceMarkRecord(peak: $0.peak, setAt: $0.setAt.timeIntervalSinceReferenceDate) },
            balance: balance, now: now.timeIntervalSinceReferenceDate
        ).map { DeepSeekBaseline.Mark(peak: $0.peak, setAt: Date(timeIntervalSinceReferenceDate: $0.setAt)) }
    }

    // MARK: Prices

    static func price(_ price: ModelPrice) -> PriceRecord {
        PriceRecord(
            input: price.input, output: price.output, cacheRead: price.cacheRead, cacheWrite: price.cacheWrite,
            name: price.name,
            tiers: price.tiers?.map {
                RateRecord(threshold: Int64($0.threshold), input: $0.input, output: $0.output,
                           cacheRead: $0.cacheRead, cacheWrite: $0.cacheWrite)
            }
        )
    }

    static func price(_ record: PriceRecord) -> ModelPrice {
        ModelPrice(
            input: record.input, output: record.output, cacheRead: record.cacheRead,
            cacheWrite: record.cacheWrite, name: record.name,
            tiers: record.tiers?.map {
                ModelPrice.ContextTier(threshold: Int($0.threshold), input: $0.input, output: $0.output,
                                       cacheRead: $0.cacheRead, cacheWrite: $0.cacheWrite)
            }
        )
    }

    /// The last few tables handed to the core: sending one is the costly
    /// part, and comparing a dictionary with itself is not.
    private static let books = OSAllocatedUnfairLock(uncheckedState: [(table: [String: ModelPrice], book: PriceBook)]())

    static func book(_ table: [String: ModelPrice]) -> PriceBook {
        books.withLockUnchecked { held in
            if let index = held.firstIndex(where: { $0.table == table }) {
                let found = held.remove(at: index)
                held.insert(found, at: 0)
                return found.book
            }
            let book = PriceBook(entries: table.mapValues(price))
            held.insert((table, book), at: 0)
            if held.count > 3 { held.removeLast() }
            return book
        }
    }

    static func priceTable(_ data: Data) -> [String: ModelPrice]? {
        guard let table = PulseRust.priceTable(bytes: data) else { return nil }
        RustMode.used("priceTable")
        return table.mapValues(price)
    }

    static func tally(_ tally: TokenTally) -> TallyRecord {
        TallyRecord(
            input: Int64(tally.input), cacheWrite: Int64(tally.cacheWrite), cacheRead: Int64(tally.cacheRead),
            output: Int64(tally.output), cacheWrite1h: Int64(tally.cacheWrite1h),
            repliesWithoutCacheFields: Int64(tally.repliesWithoutCacheFields),
            bands: tally.contextBands.map { band, t in
                BandRecord(band: Int64(band), input: Int64(t.input), cacheWrite: Int64(t.cacheWrite),
                           cacheRead: Int64(t.cacheRead), output: Int64(t.output), cacheWrite1h: Int64(t.cacheWrite1h))
            }
        )
    }

    static func tally(_ record: TallyRecord) -> TokenTally {
        var tally = TokenTally()
        tally.input = Int(record.input)
        tally.cacheWrite = Int(record.cacheWrite)
        tally.cacheRead = Int(record.cacheRead)
        tally.output = Int(record.output)
        tally.cacheWrite1h = Int(record.cacheWrite1h)
        tally.repliesWithoutCacheFields = Int(record.repliesWithoutCacheFields)
        for band in record.bands {
            var part = TokenTally()
            part.input = Int(band.input)
            part.cacheWrite = Int(band.cacheWrite)
            part.cacheRead = Int(band.cacheRead)
            part.output = Int(band.output)
            part.cacheWrite1h = Int(band.cacheWrite1h)
            tally.contextBands[Int(band.band)] = part
        }
        return tally
    }

    static func cost(_ tally: TokenTally, at price: ModelPrice) -> TokenCost {
        RustMode.used("costBreakdown")
        let cost = costBreakdown(record: self.tally(tally), rates: self.price(price))
        return TokenCost(input: cost.input, cacheWrite: cost.cacheWrite, cacheRead: cost.cacheRead, output: cost.output)
    }

    // MARK: Money

    static func rate(_ code: String, in conversion: Money.Conversion) -> Double? {
        RustMode.used("moneyRate")
        return moneyRate(code: code, rates: conversion.rates, manual: conversion.manual)
    }

    static func converted(_ usd: Double, in conversion: Money.Conversion) -> (amount: Double, code: String) {
        RustMode.used("moneyConverted")
        let result = moneyConverted(usd: usd, currency: conversion.currency.code,
                                    rates: conversion.rates, manual: conversion.manual)
        return (result.amount, result.code)
    }

    static func exchangeRates(_ data: Data, fetchedAt: Date) -> ExchangeRates.Stored? {
        guard let stored = PulseRust.exchangeRates(bytes: data, fetchedAt: fetchedAt.timeIntervalSinceReferenceDate)
        else { return nil }
        RustMode.used("exchangeRates")
        return ExchangeRates.Stored(
            updatedAt: Date(timeIntervalSinceReferenceDate: stored.updatedAt),
            nextUpdateAt: Date(timeIntervalSinceReferenceDate: stored.nextUpdateAt),
            fetchedAt: fetchedAt, rates: stored.rates
        )
    }

    static func isDue(_ kept: ExchangeRates.Stored, now: Date) -> Bool {
        RustMode.used("exchangeDue")
        return exchangeDue(
            nextUpdateAt: kept.nextUpdateAt.timeIntervalSinceReferenceDate,
            fetchedAt: kept.fetchedAt.timeIntervalSinceReferenceDate, now: now.timeIntervalSinceReferenceDate
        )
    }

    // MARK: Extensions

    static func extensionReading(_ data: Data, for account: AccountKey, now: Date) -> ProviderUsage? {
        guard let bytes = PulseRust.extensionReading(
            bytes: data, account: account.id, now: now.timeIntervalSinceReferenceDate),
              let usage = RustReading.decode(bytes, for: account, money: {
                  Money.reported($0.amount, code: $0.currency)
              })
        else { return nil }
        RustMode.used("extensionReading")
        return usage
    }
}
