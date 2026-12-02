// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// When a pass runs and what it asks. Each rule is pure and takes its clock and
/// cadence as arguments, so `RefreshPacingTests` pins them without a store.
extension UsageStore {
    /// **No primary account is not no cadence.** Added accounts and extensions
    /// are read on every tick, so a rail of only those runs on the user's fixed
    /// interval; falling to the adaptive one made "every minute" wait half an hour.
    nonisolated static func timerWait(primaryWaits: [TimeInterval], fixed: TimeInterval?, adaptive: TimeInterval) -> TimeInterval {
        max(primaryWaits.min() ?? fixed ?? adaptive, 15)
    }

    /// A second of slack, so a timer that fires a hair early does not skip the
    /// very provider it woke up for and sleep another full interval.
    nonisolated static let dueSlack: TimeInterval = 1

    /// **`dueOnly` is true for exactly one caller: the timer.** Every other
    /// `refresh()` (a setting changed, a window reset, the display woke, stale
    /// figures under the pointer) must look now: a pass that skipped DeepSeek's
    /// basis switch because it was asked a minute ago left the old ring on screen.
    nonisolated static func providersToAsk(
        from accounts: [AccountKey],
        dueOnly: Bool,
        askedAt: [String: Date],
        interval: (Provider) -> TimeInterval,
        now: Date
    ) -> Set<Provider> {
        Set(
            accounts
                .filter(\.isPrimary)
                .map(\.provider)
                .filter { provider in
                    guard dueOnly else { return true }
                    guard let asked = askedAt[AccountKey(provider).id] else { return true }
                    return now.timeIntervalSince(asked) >= interval(provider) - dueSlack
                }
        )
    }

    /// Longer than any pass can take, since every request has its own timeout
    /// and they run side by side. `scheduleNext` only runs when a pass
    /// finishes, so without this ceiling a lost pass stops the loop for good.
    static let passCeiling: TimeInterval = 180

    /// What the service returned (`raw`) and what the cache made of it
    /// (`fetched`). The commit loop and `didAnythingMove` read the same rows;
    /// two hand-kept lists once drifted (Devin's moves never shortened the interval).
    struct BatchResult: Sendable {
        let provider: Provider
        let raw: ProviderUsage
        let fetched: ProviderUsage
    }

    /// Compares windows only: `observedAt` moves on every successful fetch, so
    /// counting it would keep the loop from ever slowing down.
    nonisolated static func didAnythingMove(
        _ results: [BatchResult],
        previous: [String: ProviderUsage]
    ) -> Bool {
        results.contains { result in
            previous[AccountKey(result.provider).id]?.windows != result.fetched.windows
        }
    }
}
