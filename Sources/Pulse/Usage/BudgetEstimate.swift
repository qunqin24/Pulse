// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// What a rate-limit window is worth in money.
///
/// The providers publish a percentage and nothing else — they will tell you a
/// weekly limit is 3% gone, never what the other 97% is worth. But the two
/// halves of that answer are both here: they report the percentage, and the
/// local logs say what was actually spent in the same stretch of time. Divide
/// one by the other and the window has a price.
///
/// This is the one number in Pulse that is **inferred rather than reported**,
/// so it is labelled as an estimate wherever it appears, and it is withheld
/// rather than guessed when the inputs can't support it:
///
/// - Too little used, and the percentage's own rounding swamps the answer —
///   at 1% used, a provider reporting whole numbers could mean anywhere from
///   0.5% to 1.5%, a three-fold spread in the result.
/// - Logs that start after the window did miss part of the spending, which
///   would put the window's worth too low.
/// - Work done on another machine is invisible here, and pulls the same way.
///   Nothing can detect that, which is the honest limit of this figure.
struct BudgetEstimate: Sendable, Equatable {
    /// What the whole window is worth.
    let full: Double
    /// What is left of it.
    let remaining: Double
    /// What has already gone, by this Mac's reckoning.
    let spent: Double
}

/// The models a limit scoped to some of them draws on, matched by raw model
/// id (lowercased). Plain data rather than a closure, so a card can be handed
/// one and still compare equal.
struct ModelFilter: Equatable, Sendable {
    /// Accepted when the id starts with one of these; empty accepts any.
    var prefixes: [String] = []
    /// Rejected when the id starts with one of these.
    var excludedPrefixes: [String] = []
    /// Rejected when the id contains one of these.
    var excludedWords: [String] = []
    /// When set, accepted only if the id contains it.
    var word: String? = nil

    func accepts(_ model: String) -> Bool {
        let id = model.lowercased()
        if !prefixes.isEmpty, !prefixes.contains(where: id.hasPrefix) { return false }
        if excludedPrefixes.contains(where: id.hasPrefix) { return false }
        if excludedWords.contains(where: id.contains) { return false }
        if let word, !id.contains(word) { return false }
        return true
    }
}

enum BudgetEstimator {
    /// Which models a scoped limit draws on, or nil where that is not known —
    /// and a scoped limit with no filter is not estimated.
    ///
    /// **Antigravity only**, by its bucket ids (measured with `agy`, see
    /// [Docs/providers/antigravity.md](../../Docs/providers/antigravity.md)):
    /// `gemini-…` is the Gemini group, `3p-…` the Claude and GPT one, and
    /// `gemini-argon-…` the weekly Gemini 4 Argon allowance some plans have
    /// apart from the Gemini one. Where that Argon allowance is there, Argon's
    /// models (`gemini-4-argon-trial`) are its and not the Gemini group's;
    /// where it is not, the plan folds Argon into the Gemini group.
    /// - Parameter siblings: every limit of the reading, not one group's.
    static func modelFilter(for window: UsageWindow, provider: Provider, siblings: [UsageWindow]) -> ModelFilter? {
        if RustMode.enabled { return RustCalc.modelFilter(for: window, provider: provider, siblings: siblings) }
        guard provider == .antigravity, window.scope != nil else { return nil }
        let id = window.id.lowercased()
        if id.contains("argon") { return ModelFilter(word: "argon") }
        if id.hasPrefix("gemini") {
            let separateArgon = siblings.contains { $0.id.lowercased().contains("argon") }
            return ModelFilter(prefixes: ["gemini"], excludedWords: separateArgon ? ["argon"] : [])
        }
        if id.hasPrefix("3p") { return ModelFilter(excludedPrefixes: ["gemini"]) }
        return nil
    }

    /// The filter for each of a reading's scoped limits, by window id.
    static func modelFilters(for usage: ProviderUsage) -> [String: ModelFilter] {
        usage.windows.reduce(into: [:]) { filters, window in
            filters[window.id] = modelFilter(for: window, provider: usage.provider, siblings: usage.windows)
        }
    }

    /// Below this the percentage is too coarse to divide by. The providers
    /// report whole numbers, so at p% used the true figure is anywhere in a
    /// point around p and the answer moves by up to 1/p — and it moves as a
    /// **sawtooth**: the spend climbs while the percentage holds, then the
    /// percentage ticks and the figure drops. At 2% that was half the figure
    /// (a five-hour window read about $129 that could as well be $200), which is
    /// noise, not an estimate. At 5% it is a tenth.
    static let minimumUsed = 0.05
    /// And below this there isn't enough money in play to be worth reporting.
    static let minimumSpend = 0.20

    /// "$220": whole units from a hundred up, because the figure is an
    /// estimate and cents would claim a precision it does not have, in the
    /// currency chosen in Settings (`Money.estimate`). Shared by the account's
    /// settings pane and the detailed card, so the two agree.
    ///
    /// **No "≈".** Every place that shows it already says in words that it is
    /// an estimate — "Estimated value" on the card, the group and its
    /// explanation in Settings — and the sign beside the words said it twice.
    static func approximate(_ amount: Double) -> String {
        Money.estimate(amount, wholeFrom: 100)
    }

    /// - Parameter observedAt: when the percentage was read. The spend is
    ///   counted **up to that moment**, not to now: the percentage does not
    ///   move between readings while the logs do, and counting what was spent
    ///   since the last reading against the old percentage set the figure
    ///   high by however much work the refresh interval held.
    static func estimate(
        for window: UsageWindow,
        ledger: UsageLedger,
        observedAt: Date?,
        models: ModelFilter? = nil,
        now: Date = Date()
    ) -> BudgetEstimate? {
        if RustMode.enabled {
            return RustCalc.estimate(for: window, ledger: ledger, observedAt: observedAt, models: models, now: now)
        }
        guard
            window.windowSeconds > 0,
            // **A length that only orders the rows is not a period.** Kimi's
            // weekly allowance states a reset and no length; seven days back
            // from the reset is a guess at when its spending began, and the
            // estimate would divide the logs over a span nobody reported.
            window.reportsLength,
            let resets = window.resetsAt,
            // Account-wide windows, or a scoped one whose models are known
            // (`modelFilter`). A limit scoped to one model is spent by that
            // model alone, but the logs' spending for the period is everything
            // together — dividing one by the other priced Claude Code's
            // 2%-used Fable window at ten thousand dollars, because almost all
            // of the money in it had gone through Opus.
            window.scope == nil || models != nil,
            window.usedFraction >= minimumUsed
        else { return nil }

        let opened = resets.addingTimeInterval(-Double(window.windowSeconds))
        // Read inside this window, or the percentage is another window's.
        let read = min(observedAt ?? now, now)
        guard opened < read, read < resets else { return nil }

        // Logs that begin after the window did would only show part of the
        // spending, and the shortfall lands straight in the answer.
        guard let firstLogged = ledger.slots.first?.start, firstLogged <= opened else { return nil }

        let counted: Double? = if let models {
            ledger.cost(from: opened, to: read, models: models.accepts)
        } else {
            ledger.cost(from: opened, to: read)
        }
        guard let spent = counted, spent >= minimumSpend else { return nil }

        let full = spent / window.usedFraction
        return BudgetEstimate(full: full, remaining: max(full - spent, 0), spent: spent)
    }
}
