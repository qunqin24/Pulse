import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// Opt-in visual render of the quota usage curve on the floating detail card
/// and in Settings (#138):
///
///     PULSE_QUOTA_CURVE_PREVIEW=/tmp/quota-curve swift test --filter QuotaCurveRenderTests
@Suite("Quota curve render", .serialized)
@MainActor
struct QuotaCurveRenderTests {
    nonisolated(unsafe) private static var retained: [AnyObject] = []

    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_QUOTA_CURVE_PREVIEW"] != nil))
    func renderPreviews() async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_QUOTA_CURVE_PREVIEW"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)

        LocalizationSource.use(.chineseSimplified)
        defer { LocalizationSource.use(.system) }

        let arguments = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
        UserDefaults.standard.setVolatileDomain(
            arguments.merging(["AppleLanguages": ["zh-Hans"], "AppleLocale": "zh_CN"]) { $1 },
            forName: UserDefaults.argumentDomain
        )
        defer { UserDefaults.standard.setVolatileDomain(arguments, forName: UserDefaults.argumentDomain) }

        PanelMetrics.showDetailedCard(true)
        defer { PanelMetrics.showDetailedCard(false) }

        try await renderPanelCards(to: folder.appendingPathComponent("quota-curve-panel-cards.png"))
        try await renderSettingsCards(to: folder.appendingPathComponent("quota-curve-settings-cards.png"))
        try await renderSettingsWindow(to: folder.appendingPathComponent("quota-curve-settings-window.png"))
    }

    private func todayTime(hour: Int, minute: Int) -> Date {
        let calendar = Calendar.current
        var components = calendar.dateComponents([.year, .month, .day], from: Date())
        components.hour = hour
        components.minute = minute
        return calendar.date(from: components) ?? Date()
    }

    /// Populates a realistic current-cycle curve (09:00 0% used -> 12:35 58% used, i.e. 100% -> 42% left)
    /// preceded by an earlier cycle so the 24-hour view shows a clean reset break.
    private func seedHistory(_ history: QuotaHistory, account: AccountKey, now: Date) -> ProviderUsage {
        let earlierReset = now.addingTimeInterval(-3.5 * 3_600)
        let activeReset = now.addingTimeInterval(1.5 * 3_600)
        let weeklyReset = now.addingTimeInterval(4 * 86_400)

        // Earlier 5-hour cycle within the last 24 hours.
        let earlierSamples: [(TimeInterval, Double, Double)] = [
            (-16.0 * 3_600, 0.08, 0.14),
            (-14.5 * 3_600, 0.26, 0.17),
            (-13.0 * 3_600, 0.54, 0.21),
            (-11.5 * 3_600, 0.78, 0.24),
            (-10.2 * 3_600, 0.86, 0.26),
        ]
        for (offset, fiveHourUsed, weeklyUsed) in earlierSamples {
            let stamp = now.addingTimeInterval(offset)
            let reading = ProviderUsage(
                account: account,
                windows: [
                    UsageWindow(id: "fiveHour", kind: .fiveHour, scope: nil, usedFraction: fiveHourUsed, windowSeconds: 18_000, resetsAt: earlierReset),
                    UsageWindow(id: "weekly", kind: .weekly, scope: nil, usedFraction: weeklyUsed, windowSeconds: 604_800, resetsAt: weeklyReset),
                ],
                observedAt: stamp,
                state: .live,
                plan: "Max",
                creditBalance: nil
            )
            history.observe(reading, as: account, now: stamp)
        }

        // Active 5-hour cycle: 0% -> 58% used (100% -> 42% remaining).
        let activeSamples: [(TimeInterval, Double, Double)] = [
            (-3.5 * 3_600, 0.00, 0.26),
            (-3.1 * 3_600, 0.06, 0.27),
            (-2.6 * 3_600, 0.18, 0.29),
            (-2.1 * 3_600, 0.28, 0.30),
            (-1.5 * 3_600, 0.34, 0.31),
            (-1.0 * 3_600, 0.45, 0.33),
            (-0.5 * 3_600, 0.52, 0.34),
            (0, 0.58, 0.35),
        ]
        var latest: ProviderUsage!
        for (offset, fiveHourUsed, weeklyUsed) in activeSamples {
            let stamp = now.addingTimeInterval(offset)
            let reading = ProviderUsage(
                account: account,
                windows: [
                    UsageWindow(id: "fiveHour", kind: .fiveHour, scope: nil, usedFraction: fiveHourUsed, windowSeconds: 18_000, resetsAt: activeReset),
                    UsageWindow(id: "weekly", kind: .weekly, scope: nil, usedFraction: weeklyUsed, windowSeconds: 604_800, resetsAt: weeklyReset),
                ],
                observedAt: stamp,
                state: .live,
                plan: "Max",
                creditBalance: nil
            )
            history.observe(reading, as: account, now: stamp)
            latest = reading
        }
        return latest
    }

    /// Floating rail + hover detail cards comparing "Show remaining" (100% -> 42% descending)
    /// and "Used" (0% -> 58% ascending).
    private func renderPanelCards(to url: URL) async throws {
        let now = todayTime(hour: 12, minute: 35)
        let account = AccountKey(.claudeCode)
        let history = QuotaHistory(file: nil)
        let usage = seedHistory(history, account: account, now: now)
        let headline = try #require(usage.windows.first)
        let series = history.series(for: account, window: headline, span: .currentWindow, now: now)
        let curve = UsageDetailCard.QuotaCurve(window: headline, series: series)

        let entries: [RailEntry] = [
            RailEntry(usage: usage, headline: headline, slot: RailSlot(account), title: "Claude Code", showsRemaining: true),
            RailEntry(
                usage: ProviderUsage(
                    account: AccountKey(.codex),
                    windows: [UsageWindow(id: "fiveHour", kind: .fiveHour, scope: nil, usedFraction: 0.82, windowSeconds: 18_000, resetsAt: now.addingTimeInterval(2_400))],
                    observedAt: now, state: .live, plan: "Pro", creditBalance: nil
                ),
                headline: UsageWindow(id: "fiveHour", kind: .fiveHour, scope: nil, usedFraction: 0.82, windowSeconds: 18_000, resetsAt: now.addingTimeInterval(2_400)),
                slot: RailSlot(AccountKey(.codex)),
                title: "Codex",
                showsRemaining: true
            ),
            RailEntry(
                usage: ProviderUsage(
                    account: AccountKey(.antigravity),
                    windows: [UsageWindow(id: "fiveHour", kind: .fiveHour, scope: nil, usedFraction: 0.24, windowSeconds: 18_000, resetsAt: now.addingTimeInterval(7_200))],
                    observedAt: now, state: .live, plan: "Pro", creditBalance: nil
                ),
                headline: UsageWindow(id: "fiveHour", kind: .fiveHour, scope: nil, usedFraction: 0.24, windowSeconds: 18_000, resetsAt: now.addingTimeInterval(7_200)),
                slot: RailSlot(AccountKey(.antigravity)),
                title: "Antigravity",
                showsRemaining: true
            ),
        ]

        let parts: Set<CardPart> = [.plan, .updated, .usageCurve]
        let remainingCard = UsageDetailCard(
            usage: usage,
            title: "Claude Code",
            edge: .right,
            showsRemaining: true,
            parts: parts,
            quotaCurve: curve,
            pointerCenter: 72
        )
        let usedCard = UsageDetailCard(
            usage: usage,
            title: "Claude Code",
            edge: .left,
            showsRemaining: false,
            parts: parts,
            quotaCurve: curve,
            pointerCenter: 72
        )

        let showcase = HStack(alignment: .top, spacing: 36) {
            VStack(alignment: .center, spacing: 14) {
                HStack(alignment: .top, spacing: DetailCardLayout.horizontalGap) {
                    remainingCard
                    UsageDockView(
                        entries: entries,
                        selectedSlot: account.id,
                        edge: .right,
                        isDocked: false,
                        onEnter: { _ in }
                    )
                    .fixedSize()
                }
                .environment(\.colorScheme, .dark)
                .foregroundStyle(.primary)

                Text(verbatim: "显示剩余量（100% → 42%）")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Color(white: 0.35))
            }

            VStack(alignment: .center, spacing: 14) {
                usedCard
                    .environment(\.colorScheme, .dark)
                    .foregroundStyle(.primary)

                Text(verbatim: "显示已用量（0% → 58%）")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Color(white: 0.35))
            }
        }
        .padding(36)
        .background(
            RoundedRectangle(cornerRadius: 24, style: .continuous)
                .fill(Color(red: 0.95, green: 0.955, blue: 0.965))
        )

        try await writeLiveWindow(showcase, to: url, appearance: .aqua)
    }

    /// Close-up of the interactive Settings cards: dark mode "本轮周期" (remaining)
    /// alongside light mode "24 小时" showing the clean break across a cycle reset.
    private func renderSettingsCards(to url: URL) async throws {
        let (defaultsA, cleanupA) = TestDefaults.make("curve-shot-a")
        defer { cleanupA() }
        let (defaultsB, cleanupB) = TestDefaults.make("curve-shot-b")
        defer { cleanupB() }

        let now = todayTime(hour: 12, minute: 35)
        let account = AccountKey(.claudeCode)

        let settingsRemaining = AppSettings(enabledAccounts: [account.id], defaults: defaultsA)
        settingsRemaining.showsRemaining = true
        let historyA = QuotaHistory(file: nil)
        let usageA = seedHistory(historyA, account: account, now: now)
        let storeA = UsageStore(settings: settingsRemaining, quotaHistory: historyA)

        let settingsUsed = AppSettings(enabledAccounts: [account.id], defaults: defaultsB)
        settingsUsed.showsRemaining = false
        settingsUsed.setQuotaCurveSpan(.day, for: account)
        let historyB = QuotaHistory(file: nil)
        let usageB = seedHistory(historyB, account: account, now: now)
        let storeB = UsageStore(settings: settingsUsed, quotaHistory: historyB)

        let view = VStack(alignment: .leading, spacing: 24) {
            VStack(alignment: .leading, spacing: 10) {
                Text(verbatim: "深色外观 · 本轮周期（显示剩余量）")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(.secondary)
                AccountQuotaCurveGroup(
                    account: account,
                    store: storeA,
                    settings: settingsRemaining,
                    reading: usageA
                )
            }
            .padding(22)
            .frame(width: 600)
            .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Color(white: 0.13)))
            .environment(\.colorScheme, .dark)

            VStack(alignment: .leading, spacing: 10) {
                Text(verbatim: "浅色外观 · 24 小时跨周期视图（重置边界自动断开）")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(.secondary)
                AccountQuotaCurveGroup(
                    account: account,
                    store: storeB,
                    settings: settingsUsed,
                    reading: usageB
                )
            }
            .padding(22)
            .frame(width: 600)
            .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Color(nsColor: .windowBackgroundColor)))
            .environment(\.colorScheme, .light)
        }
        .padding(28)
        .background(Color(white: 0.90))

        try await writeLiveWindow(view, to: url, appearance: .aqua)
    }

    /// Full Settings window on Claude Code's account pane showing Current usage
    /// and Usage curve in context.
    private func renderSettingsWindow(to url: URL) async throws {
        let (defaults, cleanup) = TestDefaults.make("curve-window-shot")
        defer { cleanup() }
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("curve-win-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratch) }

        let now = Date().addingTimeInterval(-25)
        let account = AccountKey(.claudeCode)
        let settings = AppSettings(
            enabledAccounts: Set([Provider.claudeCode, .codex, .antigravity, .cursor, .deepSeek].map(\.rawValue)),
            defaults: defaults
        )
        let history = QuotaHistory(file: nil)
        let seeded = seedHistory(history, account: account, now: now)
        let alerts = UsageAlerts(
            settings: settings,
            file: scratch.appendingPathComponent("alerts.json"),
            outageFile: scratch.appendingPathComponent("outages.json")
        )

        struct FixedService: UsageServiceFactory {
            let reading: ProviderUsage
            func fetch(for account: AccountKey, key: String?) -> UsageFetch {
                let answer = account == reading.account ? reading : .unavailable(account, reason: .loading)
                return { answer }
            }
            func storedKey(for provider: Provider) -> String? { nil }
        }

        let cache = UsageCache(file: scratch.appendingPathComponent("cache.json"))
        let store = UsageStore(
            settings: settings,
            alerts: alerts,
            quotaHistory: history,
            services: FixedService(reading: seeded),
            cache: cache,
            clock: { now }
        )
        store.refresh(account)
        try await Task.sleep(for: .milliseconds(800))

        let navigation = SettingsNavigation()
        navigation.open(.account(account))

        let windowView = NavigationSplitView(columnVisibility: .constant(.all)) {
            SettingsSidebar(settings: settings, navigation: navigation, search: "")
                .toolbar(removing: .sidebarToggle)
                .frame(minWidth: 220)
                .navigationSplitViewColumnWidth(min: 220, ideal: 240, max: 320)
                .searchable(text: .constant(""), placement: .sidebar)
        } detail: {
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    CardContentGroup(account: account, store: store, settings: settings)
                    AccountLiveUsageGroup(account: account, store: store, settings: settings, reading: seeded)
                    AccountQuotaCurveGroup(account: account, store: store, settings: settings, reading: seeded)
                }
                .padding(24)
            }
            .navigationTitle(settings.label(for: account))
        }

        _ = NSApplication.shared
        let window = WindowCapture.ActiveWindow(
            contentRect: NSRect(origin: WindowCapture.offscreen, size: CGSize(width: 920, height: 800)),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        window.toolbarStyle = .unified
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .aqua)
        let host = NSHostingView(rootView: windowView.environment(\.controlActiveState, .key))
        host.sceneBridgingOptions = [.toolbars, .title]
        window.contentView = host
        window.setFrameOrigin(WindowCapture.offscreen)
        window.orderFrontRegardless()
        Self.retained.append(window)

        try await Task.sleep(for: .seconds(1.2))
        let image = try #require(WindowCapture.image(of: window))
        let data = try #require(NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]))
        try data.write(to: url)
    }

    private func writeLiveWindow<V: View>(_ view: V, to url: URL, appearance: NSAppearance.Name) async throws {
        _ = NSApplication.shared
        let host = NSHostingView(rootView: view.environment(\.controlActiveState, .key))
        host.appearance = NSAppearance(named: appearance)
        var size = host.fittingSize
        let window = WindowCapture.ActiveWindow(
            contentRect: CGRect(origin: WindowCapture.offscreen, size: size),
            styleMask: .borderless,
            backing: .buffered,
            defer: false
        )
        window.appearance = NSAppearance(named: appearance)
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = false
        window.contentView = host
        window.setFrameOrigin(WindowCapture.offscreen)
        window.orderFrontRegardless()
        Self.retained.append(window)

        for _ in 0..<5 {
            host.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(250))
            let next = host.fittingSize
            if next == size { break }
            size = next
            window.setContentSize(size)
            window.setFrameOrigin(WindowCapture.offscreen)
        }
        try await Task.sleep(for: .milliseconds(300))
        host.layoutSubtreeIfNeeded()

        let image = try #require(WindowCapture.image(of: window))
        let data = try #require(NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]))
        try data.write(to: url)
    }
}
