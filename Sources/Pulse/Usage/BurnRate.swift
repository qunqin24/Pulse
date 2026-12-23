// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// How a limit is being spent against its own window: whether you are ahead of
/// an even burn, and whether it will last.
///
/// **Everything here comes from one reading.** How much is gone and how far
/// through the window the clock is are both in it (the second draws the
/// window-clock arc), so the rate is the first divided by the second. No
/// history is kept and there is no reset to detect: a window that has turned
/// over simply reports a small elapsed share again.
///
/// A *trailing* rate over the last two dozen readings was tried and dropped:
/// over the same bursty five-hour window it ranged over a factor of **24**,
/// the cumulative one over 13.4. The idea is CodexBar's.
///
/// Two statements, and they are **not** equally trustworthy. Each is offered
/// only when the evidence carries it:
///
/// 1. **The verdict** — "expected to last". An extrapolation, but of the
///    coarsest kind: a yes or a no, which survives bursty usage far better
///    than any number does.
/// 2. **When** — "in about an hour". A prediction, and the fragile one.
///
/// A third was tried and taken out: the pace as a signed figure against an
/// even burn. "8% in reserve" under "20% used" read as *8% left*, and the
/// verdict already answers the question it supported.
enum BurnRate {
    /// Nothing is said about a window barely open. Early on, the elapsed share
    /// is so small that dividing by it turns a single burst into a rate that
    /// would empty the account before lunch — measured at 9,574 minutes on a
    /// five-hour window when the guard was missing.
    static let minimumElapsed = 0.03

    /// A prediction further out than this is not shown. It is the least
    /// certain figure in the app and it stops being actionable long before it
    /// stops being computable.
    static let horizon: TimeInterval = 2 * 3600

    struct Reading: Equatable, Sendable {
        /// Whether it is on course to run out before the window resets.
        let exhaustsBeforeReset: Bool
        /// How long until it runs out — **only** when that is before the reset
        /// and inside the horizon. Nil far more often than not, on purpose.
        let timeToExhaustion: TimeInterval?
    }

    /// What may be said about a window, or nil when nothing may be.
    ///
    /// `observedAt` is when the figures were taken, and it anchors both the
    /// window clock and the pace: moving `now` forward without a new reading
    /// must not make the same percentage look slower. At `now` the projection
    /// is still only offered while its window has not reset and, when it says
    /// the limit runs out, the projected moment has not already passed.
    static func reading(
        for window: UsageWindow,
        observedAt: Date,
        now: Date = Date()
    ) -> Reading? {
        if RustMode.enabled { return RustCalc.burnRate(window, observedAt: observedAt, now: now) }
        guard observedAt <= now else { return nil }
        // `elapsedFraction` already refuses a window whose length was chosen
        // to sort by rather than reported — which is exactly the length this
        // would otherwise divide by.
        guard let elapsed = window.elapsedFraction(at: observedAt),
              elapsed >= minimumElapsed,
              let resetsAt = window.resetsAt
        else { return nil }

        let used = min(max(window.usedFraction, 0), 1)
        // At 100% there is nothing left to run out of. The card hides this for
        // a spent limit; a full one the provider still calls usable
        // (`UsageWindow.reportsExhaustion`) must not read "Runs out" either.
        guard used < 1 || window.isSpent else { return nil }
        let untilReset = resetsAt.timeIntervalSince(observedAt)
        guard untilReset > 0 else { return nil }
        // The window has turned over since the figures were taken; a
        // projection about the old cycle must not be carried into the new one.
        guard resetsAt > now else { return nil }

        // The window's own length, from the two figures that describe it.
        let elapsedSeconds = Double(window.windowSeconds) - untilReset
        guard elapsedSeconds > 0 else { return nil }

        let perHour = used / elapsedSeconds * 3600
        guard used < 1, perHour > 0 else {
            return Reading(exhaustsBeforeReset: used >= 1, timeToExhaustion: used >= 1 ? 0 : nil)
        }

        let untilEmpty = (1 - used) / perHour * 3600
        let first = untilEmpty < untilReset
        let age = now.timeIntervalSince(observedAt)
        // The projected exhaustion is already in the past. Repeating it as
        // "runs out in…" would state a future that did not happen; say
        // nothing until a fresh reading replaces these figures.
        if first, untilEmpty <= age { return nil }

        return Reading(
            exhaustsBeforeReset: first,
            // Both filters, and they are the difference between a figure and a
            // guess: if the window resets first there is no exhaustion to
            // predict, and past two hours the answer is not actionable.
            timeToExhaustion: (first && untilEmpty - age <= horizon)
                ? untilEmpty - age
                : nil
        )
    }

    /// The forecast for one card row: a stale or undated reading has no
    /// observation moment to stand on, so it says nothing.
    static func reading(
        for usage: ProviderUsage,
        window: UsageWindow,
        now: Date = Date()
    ) -> Reading? {
        guard usage.state == .live, !usage.isCached, let observedAt = usage.observedAt else { return nil }
        return reading(for: window, observedAt: observedAt, now: now)
    }

    /// Kept for callers that already hold the single moment to measure from.
    static func reading(for window: UsageWindow, now: Date = Date()) -> Reading? {
        reading(for: window, observedAt: now, now: now)
    }

    /// "about an hour", "about 40 minutes" — **rounded, because the precision
    /// is not real.** "53 minutes" claims a minute's accuracy from a figure
    /// that moves by a factor of thirteen over one afternoon.
    static func approximate(_ seconds: TimeInterval) -> String {
        let minutes = Int((seconds / 60).rounded())
        if minutes < 15 { return .localized("under 15 minutes") }
        // Under an hour in quarters; past that in halves of an hour. The cut
        // is at 68 rather than 75 because five quarters *is* an hour and a
        // quarter — printing "about 75 minutes" between "about an hour" and
        // "about 1.5 hours" reads as a different scale for one step.
        if minutes < 68 {
            let quarters = max(Int((Double(minutes) / 15).rounded()), 1)
            return quarters == 4
                ? .localized("about an hour")
                : .localized("about \("\(quarters * 15)") minutes")
        }
        let hours = (Double(minutes) / 60 * 2).rounded() / 2
        // The reader's chosen language, not the machine's: every other
        // formatted number in the app goes through this, and a comma-decimal
        // system locale otherwise prints "about 1,5 hours" in English.
        let text = hours.formatted(
            .number.precision(.fractionLength(0...1)).locale(LocalizationSource.locale)
        )
        return .localized("about \("\(text)") hours")
    }

}
