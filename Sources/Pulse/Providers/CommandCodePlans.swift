// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// What each Command Code subscription grants per month, in US dollars.
///
/// **This is a table in a client, a compromise made with open eyes.** Pulse
/// otherwise draws no percentage without both halves, but Command Code reports
/// the monthly grant's *remainder* (`credits.monthlyCredits`) and never its
/// size, which is only on the pricing page. Its own CLI and CodexBar carry the
/// same table. Two bounds matter more than the table:
///
/// 1. **A plan this table cannot size draws no ring at all**, not zero or a
///    guess: a silent missing row must not render as an untouched allowance
///    for someone whose money is gone. CodexBar's table lacks `teams-pro` and
///    `individual-provider` today, which is what those subscribers see.
/// 2. **The row is labelled `estimated` on the card**, as the money forecast is.
///
/// The five-hour and weekly windows, spend limits and balance are reported
/// outright and do not pass through here.
///
/// **When prices change, this file goes stale**, hence apart from the service.
/// Last checked against `command-code@1.51.3`, 2026-09-09.
enum CommandCodePlans {
    /// Plan id as `subscriptions.data.planId` / `credits.planId` report it.
    static let monthlyCreditsUSD: [String: Double] = [
        "individual-go": 10,
        "individual-provider": 15,
        "individual-pro": 30,
        // Not a duplicate: the same displayed name "Pro" at two very different
        // allowances, so reasoning from the *name* fails.
        "individual-pro-v1": 80,
        "teams-pro": 40,
        "individual-goat": 70,
        "individual-max": 150,
        "individual-ultra": 300,
    ]

    /// Nil for a plan added or renamed since this shipped. Matched on the whole
    /// lowercased id; the CLI's *prefix* match would size `individual-pro-v2` as
    /// the $30 `individual-pro`, and being $50 wrong is worse than silence.
    static func monthlyCredits(forPlan id: String?) -> Double? {
        guard let id else { return nil }
        let normalized = id.lowercased().replacingOccurrences(of: "_", with: "-")
        return monthlyCreditsUSD[normalized]
    }
}
