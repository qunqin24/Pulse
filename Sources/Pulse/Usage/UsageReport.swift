// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// `Pulse --json`: the app's last readings, on stdout, for anything that isn't
/// the panel — a tmux status line, sketchybar, Raycast, a shell prompt.
///
/// **It prints the cache and never fetches.** A status line polls every few
/// seconds; asking every provider (network, keychain) at that rate is not
/// acceptable. Each account carries `observedAt` and `ageSeconds` so the
/// consumer decides what is too old.
///
/// Machine-readable tokens such as `kind` and `unitBalance.unit` are stable.
/// `creditBalance` remains display text for older consumers. See
/// [Docs/json-output.md](../../Docs/json-output.md).
enum UsageReport {
    static let modeArgument = "--json"

    /// Returns the process's exit code.
    static func run() -> Int32 {
        // The cache is an actor and `main()` is not async; a semaphore is
        // simpler than `dispatchMain()`, which never returns.
        let rail = AppSettings.storedRail()
        // Nor does it build the settings store, which is what sets the switch.
        RustMode.enabled = UserDefaults.standard.bool(forKey: AppSettings.Key.usesRustCore)
        // The command bypasses GUI startup. Honour the selected language for
        // display fields without restoring or writing any other preference.
        LocalizationSource.use(UserDefaults.standard.settingsChoice(AppSettings.Key.language) ?? .system)
        let readings = UnsafeBox<[String: ProviderUsage]>([:])
        let done = DispatchSemaphore(value: 0)

        Task {
            var found: [String: ProviderUsage] = [:]
            for account in rail.accounts {
                found[account.id] = await UsageCache.shared.lastReading(for: account)
            }
            readings.value = found
            done.signal()
        }
        done.wait()

        guard let data = encode(rail: rail, readings: readings.value, generatedAt: Date()) else {
            FileHandle.standardError.write(Data("Pulse: could not encode the report\n".utf8))
            return 1
        }

        FileHandle.standardOutput.write(data)
        FileHandle.standardOutput.write(Data("\n".utf8))
        return 0
    }

    static func encode(
        rail: AppSettings.StoredRail,
        readings: [String: ProviderUsage],
        generatedAt: Date
    ) -> Data? {
        if RustMode.enabled, let data = RustRules.report(rail: rail, readings: readings, generatedAt: generatedAt) {
            return data
        }
        let report = Report(
            generatedAt: generatedAt,
            accounts: rail.accounts.map { account in
                Account(
                    account,
                    reading: readings[account.id],
                    label: rail.labels[account.id],
                    pinned: rail.pinnedWindows[account.id],
                    generatedAt: generatedAt
                )
            }
        )

        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        // Sorted so two runs diff cleanly; pretty for people reading it by hand.
        encoder.outputFormatting = [.sortedKeys, .prettyPrinted, .withoutEscapingSlashes]
        return try? encoder.encode(report)
    }

    private struct Report: Encodable {
        let generatedAt: Date
        let accounts: [Account]
    }

    private struct Account: Encodable {
        let id: String
        let provider: String
        let name: String
        let label: String
        let plan: String?
        let creditBalance: String?
        let unitBalance: ProviderUsage.UnitBalance?
        let observedAt: Date?
        let ageSeconds: Int?
        let source: String?
        let settingsURL: URL
        /// The window the ring shows, repeated from `windows` so a status line
        /// need not re-implement which limit matters.
        let headline: Headline?
        let windows: [Window]
        /// An extension's figures that are not limits. Absent when there are
        /// none, which is every built-in provider.
        let metrics: [Metric]?

        init(
            _ account: AccountKey,
            reading: ProviderUsage?,
            label: String?,
            pinned: String?,
            generatedAt: Date
        ) {
            id = account.id
            provider = account.provider.rawValue
            name = account.provider.displayName
            self.label = label ?? account.provider.displayName
            plan = reading?.plan
            creditBalance = reading?.creditBalance
            unitBalance = reading?.unitBalance
            observedAt = reading?.observedAt
            ageSeconds = reading?.observedAt.flatMap { Int(exactly: generatedAt.timeIntervalSince($0).rounded()) }
            source = reading?.origin?.rawValue
            settingsURL = PulseLink.account(account).url
            windows = (reading?.windows ?? []).map(Window.init)
            metrics = reading.flatMap { $0.metrics.isEmpty ? nil : $0.metrics.map(Metric.init) }
            headline = reading?.headlineWindow(preferring: pinned).map(Headline.init)
        }
    }

    /// As the program stated it: its label and unit untranslated, its value
    /// unrounded, its series oldest first.
    private struct Metric: Encodable {
        let id: String
        let label: String
        let value: Double
        let unit: String?
        let history: [Point]?

        struct Point: Encodable {
            let t: Date
            let v: Double
        }

        init(_ metric: UsageMetric) {
            id = metric.id
            label = metric.label
            value = metric.value
            unit = metric.unit
            history = metric.history.isEmpty ? nil : metric.history.map { Point(t: $0.at, v: $0.value) }
        }
    }

    private struct Headline: Encodable {
        let windowId: String
        let usedPercent: Int
        let exhausted: Bool
        let resetsAt: Date?

        init(_ window: UsageWindow) {
            windowId = window.id
            usedPercent = window.percentValue()
            exhausted = window.isExhausted
            resetsAt = window.resetsAt
        }
    }

    private struct Window: Encodable {
        let id: String
        /// A stable token, not the localized name the card shows.
        let kind: String
        let scope: String?
        /// An extension's own name for this limit. Absent for every built-in
        /// provider, whose limits are named by `kind`. The program's words, so
        /// never translated.
        let label: String?
        /// The figure the ring shows — the display rule, so a status line
        /// built from this agrees with the panel.
        let usedPercent: Int
        /// The reading itself, unrounded, for anything that wants to do its
        /// own arithmetic.
        let usedFraction: Double
        let exhausted: Bool
        let windowSeconds: Int
        /// False when `windowSeconds` is only a sort key. Do not divide by it.
        let reportsLength: Bool
        /// True when the provider stated what is left but not the allowance's
        /// size, so the denominator behind `usedFraction` was inferred.
        let estimated: Bool
        /// Which inference, as a stable untranslated token: `planPrice`,
        /// `sinceTopUp` or `yourBudget`. Absent when `estimated` is false.
        let estimatedFrom: String?
        let resetsAt: Date?
        /// Not a reset: `expiringAmount`, in the allowance's own unit, lapses
        /// at `expiresAt`. Absent where the provider states no expiry.
        let expiresAt: Date?
        let expiringAmount: Double?

        init(_ window: UsageWindow) {
            id = window.id
            kind = Self.token(for: window.kind)
            scope = window.scope
            label = window.label
            usedPercent = window.percentValue()
            usedFraction = window.usedFraction
            exhausted = window.isExhausted
            windowSeconds = window.windowSeconds
            reportsLength = window.reportsLength
            estimated = window.isEstimated
            estimatedFrom = window.estimate?.rawValue
            resetsAt = window.resetsAt
            expiresAt = window.nextExpiry?.at
            expiringAmount = window.nextExpiry?.amount
        }

        /// A flat token rather than `Kind`'s synthesised `Codable` object,
        /// which is awkward to `jq`.
        private static func token(for kind: UsageWindow.Kind) -> String {
            switch kind {
            case .fiveHour: "fiveHour"
            case .weekly: "weekly"
            case .spend: "spend"
            case .balance: "balance"
            case .daily: "daily"
            case .messages: "messages"
            case .monthly: "monthly"
            case .topUp: "topUp"
            case .credits: "credits"
            case .sharedCredits: "sharedCredits"
            case .planCredits: "planCredits"
            case .dedicatedCredits: "dedicatedCredits"
            case .rewardCredits: "rewardCredits"
            case .other(let seconds): "other:\(seconds)"
            }
        }
    }
}

/// Safe only because the semaphore orders the single write before the single read.
private final class UnsafeBox<Value>: @unchecked Sendable {
    var value: Value
    init(_ value: Value) { self.value = value }
}
