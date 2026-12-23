// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import PulseRust

/// Remembers when an account's limit last turned over.
///
/// A mark on the rail may only be about something Pulse witnessed: the robot in
/// a ring cheers on it (`RobotCue`). This records the moment one of an
/// account's windows turned over, by the same test the reset notification uses
/// (`UsageWindow.hasTurnedOver(since:)`).
///
/// **Separate from `UsageAlerts`' own memory on purpose.** That loop sits
/// behind "notifications are switched on", and a mark on the rail must work
/// with every alert off. The rule is shared, the bookkeeping is not.
@MainActor
final class ResetWatch {
    /// What a window looked like when it was last seen live.
    private struct Seen {
        var fraction: Double
        var resetsAt: Date?
    }

    private var windows: [String: [String: Seen]] = [:]
    private var resets: [String: Date] = [:]

    func forget(_ account: AccountKey) {
        windows[account.id] = nil
        resets[account.id] = nil
    }

    /// Takes a reading in. Only live ones: a cached reading carries whatever
    /// was banked, which can be *lower* than what is recorded here — and a
    /// figure that falls is exactly how a reset is recognised, so running the
    /// cache through this would celebrate every network hiccup.
    func observe(_ reading: ProviderUsage, as account: AccountKey, now: Date = Date()) {
        // The same gate the alert rules use: a live, recent reading, and
        // windows that have not already outlived themselves between two polls.
        guard case .live = reading.state,
              let observedAt = reading.observedAt,
              now.timeIntervalSince(observedAt) <= UsageCache.maximumAge else { return }
        var seen = windows[account.id] ?? [:]
        if RustMode.enabled {
            RustMode.used("resetWatch")
            if let turned = PulseRust.resetWatch(
                seen: seen.map { SeenRecord(id: $0.key, fraction: $0.value.fraction,
                                            resetsAt: $0.value.resetsAt?.timeIntervalSinceReferenceDate) },
                windows: reading.windows.map(RustCalc.window), now: now.timeIntervalSinceReferenceDate
            ) {
                if turned.reset { resets[account.id] = now }
                windows[account.id] = Dictionary(turned.seen.map {
                    ($0.id, Seen(fraction: $0.fraction,
                                 resetsAt: $0.resetsAt.map(Date.init(timeIntervalSinceReferenceDate:))))
                }) { _, latest in latest }
                return
            }
        }
        for window in reading.windows where window.resetsAt.map({ $0 > now }) ?? true {
            if let previous = seen[window.id],
               window.hasTurnedOver(since: previous.fraction, resetsAt: previous.resetsAt) {
                resets[account.id] = now
            }
            seen[window.id] = Seen(fraction: window.usedFraction, resetsAt: window.resetsAt)
        }
        windows[account.id] = seen
    }

    /// Whether this account's limit turned over within the last `window`.
    ///
    /// A span rather than a flag: the answer stays true long enough for the
    /// celebration to start, then stops by itself with nothing to clear.
    func justReset(_ account: AccountKey, within window: TimeInterval = 20,
                   now: Date = Date()) -> Bool {
        guard let at = resets[account.id] else { return false }
        return now.timeIntervalSince(at) >= 0 && now.timeIntervalSince(at) <= window
    }
}
