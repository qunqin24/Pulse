// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// `GET /user/balance` says how much money is left and **nothing else** (no
/// allowance, window, reset or spend history anywhere in the API), yet a ring
/// needs a denominator. There are only three places one can come from, hence
/// exactly three modes.
enum BalanceBasis: String, CaseIterable, Identifiable, Sendable {
    /// The number is one Pulse **watched**, not made up, hence the default.
    case sinceTopUp
    case balanceOnly
    case budget

    var id: String { rawValue }

    var title: String {
        switch self {
        case .sinceTopUp: .localized("Since top-up")
        case .balanceOnly: .localized("Balance only")
        case .budget: .localized("My budget")
        }
    }

    static let `default`: BalanceBasis = .sinceTopUp
}

/// The denominator behind `BalanceBasis.sinceTopUp`: **measured, not inferred**.
/// Pulse reads the balance every refresh (2 to 30 minutes) and remembers the
/// peak; a balance that goes *up* can only be a top-up, which resets the mark.
///
/// On a first run there is no mark, so the first reading becomes one and the
/// ring reads 0% until money is spent; the card says since when it has watched.
///
/// One mark per currency: a CNY peak is no denominator for a USD balance.
enum DeepSeekBaseline {
    struct Mark: Codable, Equatable, Sendable {
        var peak: Double
        /// When the top-up landed, not when it was last read.
        var setAt: Date
    }

    /// Pure: a first sight and a top-up set the mark; anything else leaves it.
    static func advanced(_ mark: Mark?, seeing balance: Double, at now: Date) -> Mark {
        if RustMode.enabled, let next = RustCalc.balanceMark(mark, seeing: balance, at: now) { return next }
        guard let mark, balance <= mark.peak else {
            return Mark(peak: max(balance, 0), setAt: now)
        }
        return mark
    }

    /// A peak of zero is an account that never had credit, not one that spent it all.
    static func usedFraction(balance: Double, peak: Double) -> Double? {
        guard peak > 0 else { return nil }
        return min(max((peak - balance) / peak, 0), 1)
    }
}
