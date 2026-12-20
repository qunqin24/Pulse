import AppKit
import Foundation
import Testing
@testable import Pulse

@Suite("Quota usage curve")
@MainActor
struct QuotaHistoryTests {
    private let base = Date(timeIntervalSince1970: 1_800_000_000)

    private func makeWindow(
        id: String = "fiveHour",
        kind: UsageWindow.Kind = .fiveHour,
        used: Double,
        resetsAt: Date?,
        estimate: UsageWindow.Estimate? = nil,
        cycleID: String? = nil
    ) -> UsageWindow {
        UsageWindow(
            id: id,
            kind: kind,
            scope: nil,
            usedFraction: used,
            windowSeconds: 18_000,
            resetsAt: resetsAt,
            estimate: estimate,
            cycleID: cycleID
        )
    }

    private func makeReading(
        account: AccountKey = AccountKey(.claudeCode),
        windows: [UsageWindow],
        at date: Date,
        state: ProviderUsage.State = .live,
        isCached: Bool = false,
        origin: UsageRoute? = .endpoint,
        scope: UsageScope? = nil
    ) -> ProviderUsage {
        var usage = ProviderUsage(
            account: account,
            windows: windows,
            observedAt: date,
            state: state,
            plan: "Max",
            creditBalance: nil
        )
        usage.isCached = isCached
        usage.origin = origin
        usage.sourceScope = scope
        return usage
    }

    @Test("Records live readings, ignores cached fallbacks, and persists across restarts")
    func recordsAndPersists() throws {
        let dir = FileManager.default.temporaryDirectory
            .appending(path: "pulse-quota-history-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let file = dir.appending(path: "quota-history.json")
        let account = AccountKey(.claudeCode)
        let reset = base.addingTimeInterval(18_000)

        let history = QuotaHistory(file: file)
        history.observe(
            makeReading(windows: [makeWindow(used: 0.20, resetsAt: reset)], at: base),
            as: account,
            now: base
        )
        // A fallback cache reading must not add a duplicate sample.
        history.observe(
            makeReading(
                windows: [makeWindow(used: 0.20, resetsAt: reset)],
                at: base.addingTimeInterval(300),
                state: .stale,
                isCached: true
            ),
            as: account,
            now: base.addingTimeInterval(300)
        )
        history.observe(
            makeReading(windows: [makeWindow(used: 0.58, resetsAt: reset)], at: base.addingTimeInterval(600)),
            as: account,
            now: base.addingTimeInterval(600)
        )

        #expect(history.flush(alongside: [UsageAlerts.writeQueue, BalanceBaselines.writeQueue],
                              until: .now() + .seconds(5)))
        let reloaded = QuotaHistory(file: file)
        let current = makeWindow(used: 0.58, resetsAt: reset)
        let series = reloaded.series(for: account, window: current, span: .currentWindow, now: base.addingTimeInterval(600))

        #expect(series.isDrawable)
        #expect(series.segments.count == 1)
        #expect(series.points.map(\.usedFraction) == [0.20, 0.58])
        #expect(series.latest?.percentText(remaining: false) == "58%")
        #expect(series.latest?.percentText(remaining: true) == "42%")
    }

    @Test("An unresponsive writer cannot hold orderly shutdown beyond its deadline")
    func boundedFlush() {
        let history = QuotaHistory(file: nil)
        let queue = DispatchQueue(label: "test.paused-writer")
        queue.suspend()
        let drained = history.flush(alongside: [queue], until: .now() + .milliseconds(10))
        queue.resume()
        #expect(!drained)
        #expect(history.flush(alongside: [queue], until: .now() + .seconds(5)))
    }

    @Test("Splits cycles on window turnover: currentWindow isolates the new cycle while 24h breaks across resets")
    func cycleTurnoverSplitsSegments() {
        let history = QuotaHistory(file: nil)
        let account = AccountKey(.codex)
        let firstReset = base.addingTimeInterval(3_600)
        let secondReset = base.addingTimeInterval(21_600)

        history.observe(
            makeReading(account: account, windows: [makeWindow(used: 0.40, resetsAt: firstReset)], at: base),
            as: account,
            now: base
        )
        history.observe(
            makeReading(account: account, windows: [makeWindow(used: 0.85, resetsAt: firstReset)], at: base.addingTimeInterval(1_800)),
            as: account,
            now: base.addingTimeInterval(1_800)
        )
        // Before a sample in the new cycle arrives, a turned-over live window
        // does not borrow the old cycle's curve.
        let freshWindow = makeWindow(used: 0.05, resetsAt: secondReset)
        let beforeSample = history.series(for: account, window: freshWindow, span: .currentWindow, now: base.addingTimeInterval(3_700))
        #expect(beforeSample.points.isEmpty)
        #expect(!beforeSample.isDrawable)

        // New cycle observations land in a separate cycle segment.
        history.observe(
            makeReading(account: account, windows: [makeWindow(used: 0.05, resetsAt: secondReset)], at: base.addingTimeInterval(3_700)),
            as: account,
            now: base.addingTimeInterval(3_700)
        )
        history.observe(
            makeReading(account: account, windows: [makeWindow(used: 0.18, resetsAt: secondReset)], at: base.addingTimeInterval(5_400)),
            as: account,
            now: base.addingTimeInterval(5_400)
        )

        let active = history.series(
            for: account,
            window: makeWindow(used: 0.18, resetsAt: secondReset),
            span: .currentWindow,
            now: base.addingTimeInterval(5_400)
        )
        #expect(active.segments.count == 1)
        #expect(active.points.map(\.usedFraction) == [0.05, 0.18])

        let day = history.series(
            for: account,
            window: makeWindow(used: 0.18, resetsAt: secondReset),
            span: .day,
            now: base.addingTimeInterval(5_400)
        )
        #expect(day.isDrawable)
        #expect(day.segments.count == 2)
        #expect(day.segments[0].map(\.usedFraction) == [0.40, 0.85])
        #expect(day.segments[1].map(\.usedFraction) == [0.05, 0.18])
    }

    @Test("Rapid identical refreshes keep two points for a flat line and coalesce burst duplicates")
    func coalescesRapidIdenticalReadings() {
        let history = QuotaHistory(file: nil)
        let account = AccountKey(.claudeCode)
        let reset = base.addingTimeInterval(18_000)

        for offset in [0.0, 15.0, 30.0, 45.0] {
            let t = base.addingTimeInterval(offset)
            history.observe(
                makeReading(windows: [makeWindow(used: 0.30, resetsAt: reset)], at: t),
                as: account,
                now: t
            )
        }

        let window = makeWindow(used: 0.30, resetsAt: reset)
        let series = history.series(for: account, window: window, span: .currentWindow, now: base.addingTimeInterval(45))
        #expect(series.isDrawable)
        #expect(series.points.count == 2)
        #expect(series.first?.at == base)
        #expect(series.latest?.at == base.addingTimeInterval(45))
    }

    @Test("Isolates scopes, resets on balance-basis change, and prunes samples older than retention")
    func scopeAndBasisIsolation() {
        let history = QuotaHistory(file: nil)
        let gateway = AccountKey(.sub2api)
        let scopeA = UsageScope(route: .endpoint, organization: "https://a.example", identity: "hash-a")
        let scopeB = UsageScope(route: .endpoint, organization: "https://b.example", identity: "hash-b")
        let reset = base.addingTimeInterval(86_400 * 10)

        // Old point past 8-day retention is pruned when newer points arrive.
        let ancient = base.addingTimeInterval(-9 * 86_400)
        history.observe(
            makeReading(account: gateway, windows: [makeWindow(used: 0.10, resetsAt: reset)], at: ancient, scope: scopeA),
            as: gateway,
            now: ancient
        )
        history.observe(
            makeReading(account: gateway, windows: [makeWindow(used: 0.25, resetsAt: reset)], at: base, scope: scopeA),
            as: gateway,
            now: base
        )
        let keptA = history.series(
            for: gateway,
            window: makeWindow(used: 0.25, resetsAt: reset),
            span: .week,
            scope: scopeA,
            requiresScopeMatch: true,
            now: base
        )
        #expect(keptA.points.map(\.usedFraction) == [0.25])

        // Mismatched scope cannot read scopeA's figures, and observing scopeB replaces them.
        let wrongScope = history.series(
            for: gateway,
            window: makeWindow(used: 0.25, resetsAt: reset),
            span: .week,
            scope: scopeB,
            requiresScopeMatch: true,
            now: base
        )
        #expect(wrongScope.points.isEmpty)

        history.observe(
            makeReading(account: gateway, windows: [makeWindow(used: 0.60, resetsAt: reset)], at: base.addingTimeInterval(120), scope: scopeB),
            as: gateway,
            now: base.addingTimeInterval(120)
        )
        let keptB = history.series(
            for: gateway,
            window: makeWindow(used: 0.60, resetsAt: reset),
            span: .week,
            scope: scopeB,
            requiresScopeMatch: true,
            now: base.addingTimeInterval(120)
        )
        #expect(keptB.points.map(\.usedFraction) == [0.60])

        // Balance basis switch resets the balance window's samples.
        let deepSeek = AccountKey(.deepSeek)
        history.observe(
            makeReading(account: deepSeek, windows: [makeWindow(id: "balance", kind: .balance, used: 0.20, resetsAt: nil, estimate: .sinceTopUp)], at: base),
            as: deepSeek,
            now: base
        )
        history.observe(
            makeReading(account: deepSeek, windows: [makeWindow(id: "balance", kind: .balance, used: 0.50, resetsAt: nil, estimate: .yourBudget)], at: base.addingTimeInterval(120)),
            as: deepSeek,
            now: base.addingTimeInterval(120)
        )
        let budgetSeries = history.series(
            for: deepSeek,
            window: makeWindow(id: "balance", kind: .balance, used: 0.50, resetsAt: nil, estimate: .yourBudget),
            span: .day,
            now: base.addingTimeInterval(120)
        )
        #expect(budgetSeries.points.map(\.usedFraction) == [0.50])
    }

    @Test("Changing the numeric budget, peak or currency starts a fresh balance history")
    func denominatorChanges() throws {
        let history = QuotaHistory(file: nil)
        let account = AccountKey(.deepSeek)
        let inputs: [(BalanceBasis, Double, String)] = [
            (.budget, 100, "USD"), (.budget, 100, "USD"), (.budget, 200, "USD"),
            (.budget, 200, "CNY"), (.sinceTopUp, 200, "CNY"), (.sinceTopUp, 250, "CNY")
        ]
        for (index, input) in inputs.enumerated() {
            let (basis, amount, currency) = input
            let window = try #require(BalanceRing.window(balance: 50, currency: currency, basis: basis,
                                                          budget: amount, peak: amount, isExhausted: false))
            let date = base.addingTimeInterval(Double(index) * 120)
            history.observe(makeReading(account: account, windows: [window], at: date), as: account, now: date)
            let points = history.series(for: account, window: window, span: .week, now: date).points
            #expect(points.count == (index == 1 ? 2 : 1))
            #expect(points.last?.balanceDenominator == window.balanceDenominator)
        }
    }

    @Test("A continuously polled week keeps its oldest reading and both sides of a reset")
    func denseWeek() {
        let history = QuotaHistory(file: nil)
        let account = AccountKey(.codex)
        let lastIndex = 7 * 24 * 30
        let first = makeWindow(used: 0.9, resetsAt: nil)
        let last = makeWindow(used: 0.1, resetsAt: nil)
        for index in 0...lastIndex {
            let date = base.addingTimeInterval(Double(index) * 120)
            let window = index < 1800 ? first : last
            history.observe(makeReading(account: account, windows: [window], at: date), as: account, now: date)
        }
        let end = base.addingTimeInterval(7 * 86_400)
        let series = history.series(for: account, window: last, span: .week, now: end)
        #expect(series.first?.at == base)
        #expect(series.latest?.at == end)
        #expect(series.points.count < lastIndex)
        #expect(series.segments.count == 2)
        #expect(series.segments.first?.last?.at == base.addingTimeInterval(1799 * 120))
        #expect(series.segments.last?.first?.at == base.addingTimeInterval(1800 * 120))
    }

    @Test("Plot coordinates follow used vs remaining direction and CardPart symbol resolves")
    func plotCoordinatesAndCardPart() throws {
        let start = base
        let end = base.addingTimeInterval(3_600)
        let point = QuotaHistory.Point(at: base.addingTimeInterval(1_800), usedFraction: 0.75, resetsAt: end, cycle: 0)
        let size = CGSize(width: 210, height: 110)
        let inset: CGFloat = 5

        let usedLoc = try #require(
            QuotaCurvePlot.location(of: point, in: start...end, size: size, inset: inset, showsRemaining: false)
        )
        let leftLoc = try #require(
            QuotaCurvePlot.location(of: point, in: start...end, size: size, inset: inset, showsRemaining: true)
        )

        // Halfway across: 5 + 200 * 0.5 = 105.
        #expect(abs(usedLoc.x - 105) < 0.001)
        // 75% used sits near the top (5 + 100 * 0.25 = 30); 25% left sits near the bottom (5 + 100 * 0.75 = 80).
        #expect(abs(usedLoc.y - 30) < 0.001)
        #expect(abs(leftLoc.y - 80) < 0.001)

        // Endpoint-preserving rounding agrees with UsageWindow.
        #expect(UsageWindow.percentText(usedFraction: 0.004, remaining: false) == "1%")
        #expect(UsageWindow.percentText(usedFraction: 0.004, remaining: true) == "99%")
        #expect(UsageWindow.percentText(usedFraction: 0.996, remaining: true) == "1%")

        // CardPart.usageCurve is off by default, budgets tall card room, and uses the Kubai line chart.
        #expect(!CardPart.basic.contains(.usageCurve))
        #expect(CardPart.tall.contains(.usageCurve))
        #expect(CardPart.usageCurve.symbol == .chartLine)
    }

    @Test("Settings and floating card share the chosen curve limit and span, with persistence and split fallback")
    func syncedWindowAndSpanSelection() {
        let (defaults, cleanup) = TestDefaults.make("quotaCurveSync")
        defer { cleanup() }

        let settings = AppSettings(defaults: defaults)
        let account = AccountKey(.antigravity)
        let gemini = UsageWindow(id: "gemini-5h", kind: .fiveHour, scope: "Gemini", usedFraction: 0.12, windowSeconds: 18_000, resetsAt: base.addingTimeInterval(3_600))
        let claude = UsageWindow(id: "3p-5h", kind: .fiveHour, scope: "Claude and GPT", usedFraction: 0.0, windowSeconds: 18_000, resetsAt: base.addingTimeInterval(3_600))
        let usage = makeReading(account: account, windows: [gemini, claude], at: base)

        // Even when the ring is pinned to Claude and GPT, choosing Gemini in
        // the Usage curve group makes both Settings and the card draw Gemini.
        settings.setPinnedWindow("3p-5h", for: account)
        #expect(settings.resolvedQuotaCurveWindow(in: usage, fallback: claude)?.id == "3p-5h")

        settings.setQuotaCurveWindow("gemini-5h", for: account)
        settings.setQuotaCurveSpan(.day, for: account)
        #expect(settings.resolvedQuotaCurveWindow(in: usage, fallback: claude)?.id == "gemini-5h")
        #expect(settings.quotaCurveSpan(for: account) == .day)

        // Restoring from defaults preserves both choices.
        let restored = AppSettings.restoredSettings(from: defaults, detected: [], scan: ExtensionCatalog.Scan())
        #expect(restored.resolvedQuotaCurveWindow(in: usage, fallback: claude)?.id == "gemini-5h")
        #expect(restored.quotaCurveSpan(for: account) == .day)

        // On a split ring carrying only Claude and GPT, the card falls back to that ring's own window.
        let splitClaudeOnly = makeReading(account: account, windows: [claude], at: base)
        #expect(restored.resolvedQuotaCurveWindow(in: splitClaudeOnly, fallback: claude)?.id == "3p-5h")
    }

    @Test("Two lone points across a reset are not drawable as a line, orphan accounts expire, and disabled site moves clear history")
    func reviewRegressions() async {
        let history = QuotaHistory(file: nil)
        let codex = AccountKey(.codex)
        let firstReset = base.addingTimeInterval(3_600)
        let secondReset = base.addingTimeInterval(21_600)

        // One point in cycle 0, one point in cycle 1: neither segment can draw a line.
        history.observe(
            makeReading(account: codex, windows: [makeWindow(used: 0.80, resetsAt: firstReset)], at: base),
            as: codex,
            now: base
        )
        history.observe(
            makeReading(account: codex, windows: [makeWindow(used: 0.05, resetsAt: secondReset)], at: base.addingTimeInterval(4_000)),
            as: codex,
            now: base.addingTimeInterval(4_000)
        )
        let twoDots = history.series(
            for: codex,
            window: makeWindow(used: 0.05, resetsAt: secondReset),
            span: .day,
            now: base.addingTimeInterval(4_000)
        )
        #expect(twoDots.segments.count == 2)
        #expect(!twoDots.isDrawable)

        // Once the active cycle has a second point, accessibility summarizes only the active cycle.
        history.observe(
            makeReading(account: codex, windows: [makeWindow(used: 0.15, resetsAt: secondReset)], at: base.addingTimeInterval(5_000)),
            as: codex,
            now: base.addingTimeInterval(5_000)
        )
        let activeDrawable = history.series(
            for: codex,
            window: makeWindow(used: 0.15, resetsAt: secondReset),
            span: .day,
            now: base.addingTimeInterval(5_000)
        )
        #expect(activeDrawable.isDrawable)
        let expectedSummary = String.localized("From \("5%") used to \("15%") used.")
        #expect(QuotaCurvePlot.accessibilitySummary(of: activeDrawable, showsRemaining: false) == expectedSummary)

        // An orphan account untouched past retention is pruned when another account observes a reading.
        let later = base.addingTimeInterval(9 * 86_400)
        let claude = AccountKey(.claudeCode)
        history.observe(
            makeReading(account: claude, windows: [makeWindow(used: 0.10, resetsAt: later.addingTimeInterval(3_600))], at: later),
            as: claude,
            now: later
        )
        let expiredCodex = history.series(
            for: codex,
            window: makeWindow(used: 0.15, resetsAt: later.addingTimeInterval(3_600)),
            span: .week,
            now: later
        )
        #expect(expiredCodex.points.isEmpty)

        // Switching a provider's site while that provider is disabled still clears its quota history.
        let (defaults, cleanup) = TestDefaults.make("siteMoveDisabled")
        defer { cleanup() }
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [AccountKey(.claudeCode).id], defaults: defaults)
        let minimax = AccountKey(.minimax)
        let storeHistory = QuotaHistory(file: nil)
        let scope = UsageScope(route: .endpoint, organization: "minimax", identity: "fixture")
        let window = makeWindow(used: 0.40, resetsAt: base.addingTimeInterval(3_600))
        func samples() -> [QuotaHistory.Point] {
            storeHistory.series(for: minimax, window: window, span: .day, scope: scope,
                                requiresScopeMatch: true, now: base).points
        }
        storeHistory.observe(
            makeReading(account: minimax, windows: [window], at: base, scope: scope),
            as: minimax,
            now: base
        )
        #expect(samples().count == 1)
        let cacheURL = FileManager.default.temporaryDirectory.appending(path: "pulse-site-move-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: cacheURL) }
        let services = UsageStoreSchedulingTests.FakeServices()
        let store = UsageStore(settings: settings, quotaHistory: storeHistory, services: services,
                               cache: UsageCache(file: cacheURL), clock: { base })
        defer { store.stop() }
        settings.minimaxSite = settings.minimaxSite == .international ? .china : .international
        store.settingsChanged()

        #expect(samples().isEmpty)
        for _ in 0..<500 {
            if !store.isRefreshing { break }
            try? await Task.sleep(for: .milliseconds(10))
        }
        #expect(!store.isRefreshing)
        #expect(services.asks.all == [claude])
    }
}
