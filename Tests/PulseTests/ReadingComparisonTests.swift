// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Testing
@testable import Pulse

/// Offline checks for the real-reading comparison entry. Every reading here is
/// built from synthetic values; no preference domain, account, service or
/// credential is touched.
@Suite("Reading comparison")
struct ReadingComparisonTests {
    private static let base = Date(timeIntervalSince1970: 1_800_000_000)

    private func window(
        id: String = "synthetic-window",
        kind: UsageWindow.Kind = .weekly,
        scope: String? = "SYNTHETIC_SCOPE",
        used: Double = 0.5,
        seconds: Int = 604_800,
        resetsAt: Date? = Date(timeIntervalSince1970: 1_800_000_000),
        isExhausted: Bool = false,
        amounts: UsageWindow.Amounts? = nil,
        label: String? = "SYNTHETIC_WINDOW_NAME"
    ) -> UsageWindow {
        UsageWindow(
            id: id,
            kind: kind,
            scope: scope,
            usedFraction: used,
            windowSeconds: seconds,
            resetsAt: resetsAt,
            isExhausted: isExhausted,
            amounts: amounts,
            label: label
        )
    }

    private func reading(
        account: AccountKey = AccountKey(.codex),
        windows: [UsageWindow]? = nil,
        state: ProviderUsage.State = .live,
        origin: UsageRoute? = .endpoint,
        plan: String? = "SYNTHETIC_PLAN_TEXT",
        creditBalance: String? = nil,
        unitBalance: ProviderUsage.UnitBalance? = nil,
        creditRemaining: ProviderUsage.CreditAmount? = nil,
        balanceExhausted: Bool = false,
        isCached: Bool = false
    ) -> ProviderUsage {
        var usage = ProviderUsage(
            account: account,
            windows: windows ?? [window()],
            observedAt: Self.base,
            state: state,
            plan: plan,
            creditBalance: creditBalance,
            unitBalance: unitBalance,
            creditRemaining: creditRemaining,
            balanceExhausted: balanceExhausted,
            origin: origin
        )
        usage.isCached = isCached
        return usage
    }

    @Test("Identical live readings match and the report carries only counts")
    func matchingReport() {
        let swift = reading(
            windows: [window(id: "window-a", resetsAt: Self.base), window(id: "window-b", used: 0.2, resetsAt: nil)],
            creditRemaining: .init(amount: 12.3, currency: "USD")
        )
        let rust = reading(
            windows: [window(id: "window-a", resetsAt: Self.base), window(id: "window-b", used: 0.2, resetsAt: nil)],
            creditRemaining: .init(amount: 12.3, currency: "USD")
        )

        #expect(ReadingComparison.differences(swift, rust).isEmpty)
        let report = ReadingComparison.report(swift, rust)
        #expect(report == "match windows=2 resets=1 balance=reported")
        #expect(!report.contains("SYNTHETIC"))
    }

    @Test("A match can report no balance and still carries no names or server text")
    func matchWithoutBalance() {
        let swift = reading()
        let rust = reading()
        let report = ReadingComparison.report(swift, rust)

        #expect(report == "match windows=1 resets=1 balance=absent")
        #expect(!report.contains("SYNTHETIC"))
    }

    @Test("A separate account slot, route or window count is flagged")
    func structureDifferences() {
        let base = reading()

        let slot = ReadingComparison.differences(base, reading(account: AccountKey(.codex, slot: "SYNTHETIC_ACCOUNT")))
        #expect(slot == ["slot"])
        #expect(ReadingComparison.report(base, reading(account: AccountKey(.codex, slot: "SYNTHETIC_ACCOUNT")))
            == "different slot")

        let route = ReadingComparison.differences(base, reading(origin: .appServer))
        #expect(route == ["route"])
        #expect(ReadingComparison.report(base, reading(origin: .appServer)) == "different route")

        let count = ReadingComparison.differences(base, reading(windows: []))
        #expect(count == ["count"])
        let report = ReadingComparison.report(
            reading(windows: [window(id: "window-a"), window(id: "window-b")]),
            reading(windows: [window(id: "window-a")])
        )
        #expect(report == "different count")
        #expect(!report.contains("SYNTHETIC"))
    }

    @Test("Quota differences are all reported as quota")
    func quotaDifferences() {
        let base = window()
        let withAmounts = window(amounts: .init(used: 1, remaining: 2, limit: 3, currency: "USD"))
        let pairs: [(UsageWindow, UsageWindow)] = [
            (base, window(id: "other-window")),
            (base, window(kind: .monthly)),
            (base, window(scope: "other-scope")),
            (base, window(used: 0.6)),
            (base, window(used: .nan)),
            (base, window(seconds: 18_000)),
            (base, window(isExhausted: true)),
            (withAmounts, window(amounts: .init(used: 1.5, remaining: 2, limit: 3, currency: "USD"))),
            (withAmounts, window(amounts: .init(used: 1, remaining: 1, limit: 3, currency: "USD"))),
            (withAmounts, window(amounts: .init(used: 1, remaining: 2, limit: 4, currency: "USD"))),
            (withAmounts, window(amounts: .init(used: 1, remaining: 2, limit: 3, currency: "CNY"))),
            (withAmounts, window(amounts: nil)),
        ]
        for (left, right) in pairs {
            let a = reading(windows: [left])
            let b = reading(windows: [right])
            #expect(ReadingComparison.differences(a, b) == ["quota"])
            let report = ReadingComparison.report(a, b)
            #expect(report == "different quota")
            #expect(!report.contains("SYNTHETIC"))
        }
    }

    @Test("Small quota differences stay equal and larger ones are flagged")
    func quotaTolerance() {
        let a = reading(windows: [window(used: 0.5)])
        let within = reading(windows: [window(used: 0.5 + 1e-10)])
        let beyond = reading(windows: [window(used: 0.5 + 1e-8)])

        #expect(ReadingComparison.differences(a, within).isEmpty)
        #expect(ReadingComparison.differences(a, beyond) == ["quota"])
    }

    @Test("Reset differences are flagged, including one side missing a reset")
    func resetDifferences() {
        let dated = reading(windows: [window(resetsAt: Self.base)])
        let undated = reading(windows: [window(resetsAt: nil)])
        let near = reading(windows: [window(resetsAt: Self.base.addingTimeInterval(0.0005))])
        let moved = reading(windows: [window(resetsAt: Self.base.addingTimeInterval(0.002))])

        #expect(ReadingComparison.differences(dated, near).isEmpty)
        #expect(ReadingComparison.differences(undated, reading(windows: [window(resetsAt: nil)])).isEmpty)
        #expect(ReadingComparison.differences(dated, undated) == ["reset"])
        #expect(ReadingComparison.differences(dated, moved) == ["reset"])
        #expect(ReadingComparison.report(dated, moved) == "different reset")
    }

    @Test("Codex differences below display precision are still detected")
    func preciseCredits() {
        var inputs = ProviderInputs()
        inputs.readOnly = true
        ProviderInputs.$current.withValue(inputs) {
            let endpoint = CodexUsageService.parseUsageResponse(["credits": ["balance": "12.301"]], for: AccountKey(.codex))
            let server = CodexUsageService.parseAppServerResponse(["rateLimits": ["credits": ["balance": 12.302]]])
            #expect(endpoint.comparisonCredits == 12.301)
            #expect(server.comparisonCredits == 12.302)
            var a = reading(creditBalance: "12.3"), b = a
            a.comparisonCredits = endpoint.comparisonCredits
            b.comparisonCredits = server.comparisonCredits
            #expect(ReadingComparison.report(a, b) == "different balance")
        }
    }

    @Test("Every balance difference is flagged as balance")
    func balanceDifferences() {
        let baseline = reading(
            creditBalance: "SYNTHETIC_BALANCE_TEXT",
            unitBalance: .init(amount: 10, unit: "credits", reserved: 2),
            creditRemaining: .init(amount: 10, currency: "USD"),
            balanceExhausted: false
        )
        let variants: [ProviderUsage] = [
            reading(creditBalance: "different balance text"),
            reading(creditBalance: "SYNTHETIC_BALANCE_TEXT",
                    unitBalance: .init(amount: 11, unit: "credits", reserved: 2),
                    creditRemaining: .init(amount: 10, currency: "USD")),
            reading(creditBalance: "SYNTHETIC_BALANCE_TEXT",
                    unitBalance: .init(amount: 10, unit: "other", reserved: 2),
                    creditRemaining: .init(amount: 10, currency: "USD")),
            reading(creditBalance: "SYNTHETIC_BALANCE_TEXT",
                    unitBalance: .init(amount: 10, unit: "credits", reserved: 3),
                    creditRemaining: .init(amount: 10, currency: "USD")),
            reading(creditBalance: "SYNTHETIC_BALANCE_TEXT",
                    unitBalance: .init(amount: 10, unit: "credits", reserved: 2),
                    creditRemaining: .init(amount: 9, currency: "USD")),
            reading(creditBalance: "SYNTHETIC_BALANCE_TEXT",
                    unitBalance: .init(amount: 10, unit: "credits", reserved: 2),
                    creditRemaining: .init(amount: 10, currency: "CNY")),
            reading(creditBalance: "SYNTHETIC_BALANCE_TEXT",
                    unitBalance: .init(amount: 10, unit: "credits", reserved: 2),
                    creditRemaining: nil),
            reading(creditBalance: "SYNTHETIC_BALANCE_TEXT",
                    unitBalance: .init(amount: 10, unit: "credits", reserved: 2),
                    creditRemaining: .init(amount: 10, currency: "USD"),
                    balanceExhausted: true),
            reading(unitBalance: .init(amount: 10, unit: "credits", reserved: 2),
                    creditRemaining: .init(amount: 10, currency: "USD")),
        ]
        for variant in variants {
            #expect(ReadingComparison.differences(baseline, variant) == ["balance"])
            let report = ReadingComparison.report(baseline, variant)
            #expect(report == "different balance")
            #expect(!report.contains("SYNTHETIC"))
        }
    }

    @Test("Cached, status-line, stale, empty and failed readings never count as a match")
    func nonLiveReadingsNeverPass() {
        let live = reading()
        let cached = reading(isCached: true)
        let statusLine = reading(origin: .statusLine)
        let saved = reading(origin: .appCache)
        let stale = reading(state: .stale)
        let failed = reading(windows: [], state: .unavailable(.apiKeyRefused))
        let empty = reading(windows: [], creditBalance: nil)
        let cases: [(ProviderUsage, ProviderUsage, String)] = [
            (cached, cached, "unverified swift=cached rust=cached"),
            (saved, saved, "unverified swift=cached rust=cached"),
            (live, cached, "unverified swift=live rust=cached"),
            (statusLine, statusLine, "unverified swift=cached rust=cached"),
            (live, statusLine, "unverified swift=live rust=cached"),
            (stale, stale, "unverified swift=stale rust=stale"),
            (live, stale, "unverified swift=live rust=stale"),
            (live, failed, "unverified swift=live rust=apiKeyRefused"),
            (failed, failed, "unverified swift=apiKeyRefused rust=apiKeyRefused"),
            (empty, empty, "unverified swift=empty rust=empty"),
            (live, empty, "unverified swift=live rust=empty"),
        ]
        for (swift, rust, expected) in cases {
            let report = ReadingComparison.report(swift, rust)
            #expect(report == expected)
            #expect(!report.hasPrefix("match "))
            #expect(!report.contains("SYNTHETIC"))
        }
    }

    @Test("Every difference and failure token stays free of names and server text")
    func outputIsPrivate() {
        let left = reading(
            windows: [window(id: "SYNTHETIC_ID", scope: "SYNTHETIC_SCOPE", label: "SYNTHETIC_WINDOW_NAME")],
            creditBalance: "SYNTHETIC_BALANCE_TEXT"
        )
        let right = reading(
            account: AccountKey(.codex, slot: "SYNTHETIC_ACCOUNT"),
            windows: [window(id: "other", kind: .monthly, scope: "other", used: 0.9,
                             resetsAt: Self.base.addingTimeInterval(60), label: "other")],
            origin: .appServer,
            creditBalance: "different"
        )
        let differences = ReadingComparison.differences(left, right)
        #expect(differences == ["slot", "route", "quota", "reset", "balance"])
        let report = ReadingComparison.report(left, right)
        #expect(report == "different slot,route,quota,reset,balance")
        for forbidden in ["SYNTHETIC", "other"] {
            #expect(!report.contains(forbidden))
        }
    }
}
