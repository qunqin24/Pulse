import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// The Token spend and account pictures in `Docs/images`, drawn from the
/// current code over made-up records:
///
///     PULSE_SPEND_SHOTS=/tmp/spend-shots swift test --filter SpendScreenshotRenderTests
///
/// writes, in English, light, at 2×:
///
/// - `spend.png`, `spend-history.png`: the settings window on Token spend, at
///   the top and further down.
/// - `spend-agent.png`, `spend-model.png`: one agent, and one of its models.
/// - `account-claude-code.png`, `account-codex.png`: an account page's current
///   usage, estimated value and usage history. Not the whole page: the rest of
///   it reads this Mac's logins, conversations and the provider's status page.
///
/// Each goes in as `Docs/images/<name>.webp` via `cwebp -q 90`. No record,
/// login or setting of this Mac's is read: the pane is handed its scan
/// (`SpendPaneModel.sample`). Dates follow the day the test runs, and
/// nothing here checks a pixel; without the variable it is skipped.
@MainActor
@Suite("Token spend screenshots", .serialized)
struct SpendScreenshotRenderTests {
    nonisolated(unsafe) private static var retained: [AnyObject] = []

    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_SPEND_SHOTS"] != nil))
    func render() async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_SPEND_SHOTS"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        LocalizationSource.use(WindowCapture.language)
        defer { LocalizationSource.use(.system) }
        let arguments = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
        UserDefaults.standard.setVolatileDomain(arguments.merging(["AppleLanguages": [WindowCapture.language.bundleName ?? "en"],
                                                                    "AppleLocale": WindowCapture.language.locale.identifier]) { $1 },
                                                forName: UserDefaults.argumentDomain)
        defer { UserDefaults.standard.setVolatileDomain(arguments, forName: UserDefaults.argumentDomain) }
        _ = NSApplication.shared
        NSApp.appearance = NSAppearance(named: .aqua)

        let (defaults, cleanup) = TestDefaults.make("spend-shots")
        defer { cleanup() }
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("spend-shots-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratch) }

        let settings = AppSettings(
            enabledAccounts: Set([Provider.claudeCode, .codex, .cursor, .antigravity, .copilot, .grok,
                                  .kimiCode, .deepSeek].map(\.rawValue)),
            spendSpan: .month, readsTokenSpend: true, defaults: defaults
        )
        let store = UsageStore(settings: settings, cache: UsageCache(file: scratch.appendingPathComponent("usage.json")))
        Self.retained += [settings, store]

        try await spendShots(settings: settings, store: store, scratch: scratch, to: folder)
        try await accountShots(settings: settings, store: store, to: folder)
    }

    // MARK: Token spend

    private func spendShots(settings: AppSettings, store: UsageStore, scratch: URL, to folder: URL) async throws {
        let navigation = SettingsNavigation()
        navigation.isWindowVisible = true
        navigation.open(.spend)
        let snapshot = AgentLedgers.Snapshot(ledgers: SampleSpend.ledgers(now: Date()))
        let model = SpendPaneModel(settings: settings, navigation: navigation, sample: snapshot)
        let alerts = UsageAlerts(settings: settings, file: scratch.appendingPathComponent("alerts.json"),
                                 outageFile: scratch.appendingPathComponent("outages.json"))
        let window = WindowCapture.ActiveWindow(
            contentRect: NSRect(origin: WindowCapture.offscreen, size: CGSize(width: 1040, height: 860)),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false
        )
        window.toolbarStyle = .unified
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .aqua)
        let content = NSHostingView(
            rootView: SettingsView(
                store: store, settings: settings, placement: PanelPlacement(), update: AppUpdate(), alerts: alerts,
                shortcuts: GlobalShortcutMonitor(), navigation: navigation, spend: model, openRecap: { _ in }
            )
            .environment(\.controlActiveState, .key)
        )
        content.sceneBridgingOptions = [.toolbars, .title]
        window.contentView = content
        window.setFrameOrigin(WindowCapture.offscreen)
        window.orderFrontRegardless()
        Self.retained.append(window)
        defer { window.orderOut(nil) }

        for _ in 0..<200 where model.spend.isEmpty { try await Task.sleep(for: .milliseconds(50)) }
        try #require(!model.spend.isEmpty, "the sample records were not added up")

        // Past the reading switch and the recap row, whose switch comes out
        // grey here (`SettingsScreenshotRenderTests`).
        try await shoot(window, scrolledTo: 190, to: folder.appendingPathComponent("spend.png"))
        try await shoot(window, scrolledTo: 1_208, to: folder.appendingPathComponent("spend-history.png"))

        model.spendFocus = .claudeCode
        for _ in 0..<200 where model.focusedSpend.isEmpty { try await Task.sleep(for: .milliseconds(50)) }
        try await shoot(window, scrolledTo: 190, to: folder.appendingPathComponent("spend-agent.png"))

        model.selectedModel = SampleSpend.opus.name
        for _ in 0..<200 where model.modelSpend.isEmpty { try await Task.sleep(for: .milliseconds(50)) }
        try #require(!model.modelSpend.isEmpty, "the sample model has no records")
        try await shoot(window, scrolledTo: 190, to: folder.appendingPathComponent("spend-model.png"))
    }

    /// The window with its page scrolled `offset` points down.
    private func shoot(_ window: NSWindow, scrolledTo offset: CGFloat, to url: URL) async throws {
        try await Task.sleep(for: .seconds(1.5))
        func scrollViews(in view: NSView) -> [NSScrollView] {
            (view as? NSScrollView).map { [$0] } ?? view.subviews.flatMap(scrollViews)
        }
        // The page's, which is the widest; the other is the sidebar's.
        let page = try #require(window.contentView.map(scrollViews)?.max { $0.frame.width < $1.frame.width })
        page.contentView.scroll(to: NSPoint(x: 0, y: offset - page.contentInsets.top))
        page.reflectScrolledClipView(page.contentView)
        try await Task.sleep(for: .seconds(0.8))
        try write(window, to: url)
    }

    private func write(_ window: NSWindow, to url: URL) throws {
        let image = try #require(WindowCapture.image(of: window), "the window could not be read back")
        try #require(NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])).write(to: url)
    }

    // MARK: Accounts

    private func accountShots(settings: AppSettings, store: UsageStore, to folder: URL) async throws {
        let now = Date()
        func window(_ id: String, _ kind: UsageWindow.Kind, _ used: Double, seconds: Int, resetsIn hours: Double,
                    scope: String? = nil) -> UsageWindow {
            UsageWindow(id: id, kind: kind, scope: scope, usedFraction: used, windowSeconds: seconds,
                        resetsAt: now.addingTimeInterval(hours * 3_600), reportsLength: true)
        }
        let claude = ProviderUsage(
            account: AccountKey(.claudeCode),
            windows: [
                window("fiveHour", .fiveHour, 0.38, seconds: 18_000, resetsIn: 1.4),
                window("weekly", .weekly, 0.46, seconds: 7 * 86_400, resetsIn: 70),
                window("weeklyFable", .weekly, 0.12, seconds: 7 * 86_400, resetsIn: 70, scope: "Fable"),
            ],
            observedAt: now.addingTimeInterval(-125), state: .live, plan: "Max 5x", creditBalance: nil
        )
        let codex = ProviderUsage(
            account: AccountKey(.codex),
            windows: [
                window("primary", .fiveHour, 0.27, seconds: 18_000, resetsIn: 2.2),
                window("secondary", .weekly, 0.61, seconds: 7 * 86_400, resetsIn: 52),
            ],
            observedAt: now.addingTimeInterval(-65), state: .live, plan: "Pro", creditBalance: "2500"
        )
        let ledgers = SampleSpend.ledgers(now: now)
        let codexLedger = try #require(ledgers[.codex])
        let codexAccount = CodexAccountUsage(
            days: codexLedger.days.map { .init(date: $0.date, tokens: $0.tokens) },
            lifetimeTokens: codexLedger.allTime.tokens * 5 / 4,
            peakDailyTokens: codexLedger.days.map(\.tokens).max() ?? 0,
            currentStreakDays: 9, longestStreakDays: 31, availableResetCredits: 3,
            nextExpiringCredit: .init(title: "Limit reset", expiresAt: now.addingTimeInterval(4.9 * 86_400))
        )

        for (usage, agent, credits, name) in [(claude, SpendAgent.claudeCode, nil, "account-claude-code"),
                                              (codex, .codex, codexAccount, "account-codex")] {
            let account = usage.account
            let services = SampleReading(usage)
            let sampled = UsageStore(settings: settings, services: services, cache: UsageCache(
                file: FileManager.default.temporaryDirectory.appending(path: "spend-shots-\(UUID().uuidString).json")))
            sampled.refresh(account)
            for _ in 0..<200 where sampled.usage(for: account).windows.isEmpty {
                try await Task.sleep(for: .milliseconds(20))
            }
            let history = AccountHistoryModel(store: sampled, settings: settings, navigation: SettingsNavigation())
            let ledger = try #require(ledgers[agent])
            history.ledgers[account.provider] = ledger
            Self.retained += [sampled, history, services]

            let view = VStack(alignment: .leading, spacing: 22) {
                HStack(spacing: 8) {
                    LobeIconView(account: account, size: 18)
                    Text(verbatim: account.provider.displayName).font(.system(size: 17, weight: .semibold))
                }
                .padding(.leading, 4)
                AccountLiveUsageGroup(account: account, store: sampled, settings: settings, reading: usage)
                EstimatedValueGroup(account: account, store: sampled, history: history)
                AccountUsageCard(provider: account.provider, ledger: ledger, credits: credits)
            }
            .frame(width: 560)
            .fixedSize(horizontal: false, vertical: true)
            .padding(28)
            .background(RoundedRectangle(cornerRadius: 28, style: .continuous).fill(Color(nsColor: .windowBackgroundColor)))
            .environment(\.colorScheme, .light)
            .environment(\.controlActiveState, .key)

            let host = NSHostingView(rootView: view)
            let window = WindowCapture.ActiveWindow(
                contentRect: CGRect(origin: WindowCapture.offscreen, size: host.fittingSize), styleMask: .borderless,
                backing: .buffered, defer: false)
            window.appearance = NSAppearance(named: .aqua)
            window.isReleasedWhenClosed = false
            window.animationBehavior = .none
            window.isOpaque = false
            window.backgroundColor = .clear
            window.hasShadow = false
            window.contentView = host
            window.setFrameOrigin(WindowCapture.offscreen)
            window.orderFrontRegardless()
            Self.retained.append(window)
            try await Task.sleep(for: .seconds(1))
            try write(window, to: folder.appendingPathComponent("\(name).png"))
            window.orderOut(nil)
        }
    }

    /// One account's reading, as if its provider had answered.
    @MainActor
    private final class SampleReading: UsageServiceFactory {
        let reading: ProviderUsage
        init(_ reading: ProviderUsage) { self.reading = reading }
        func storedKey(for provider: Provider) -> String? { nil }
        func fetch(for account: AccountKey, key: String?) -> UsageFetch {
            let answer = account == reading.account ? reading : .unavailable(account, reason: .loading)
            return { answer }
        }
    }
}

/// Eleven months of made-up work by five agents, built up from quarter-hours
/// so the days, sessions, models and hours all add up to the same tokens.
enum SampleSpend {
    struct Model: Sendable {
        let id: String
        let name: String
        let price: ModelPrice
        /// Output tokens a second, for the model page's speed chart.
        let speed: Double
        /// Share of a request's tokens: fresh input, cache write, output. The
        /// rest was read from the cache.
        let mix: (input: Double, write: Double, output: Double)
    }

    static let opus = model("claude-opus-5", "Claude Opus 5", 5, 25, 0.5, 6.25, speed: 62, mix: (0.004, 0.028, 0.006))
    static let sonnet = model("claude-sonnet-5", "Claude Sonnet 5", 3, 15, 0.3, 3.75, speed: 84, mix: (0.006, 0.034, 0.008))
    static let haiku = model("claude-haiku-5", "Claude Haiku 5", 1, 5, 0.1, 1.25, speed: 150, mix: (0.01, 0.05, 0.011))
    static let sol = model("gpt-5.6-sol", "GPT-5.6 Sol", 2.5, 15, 0.25, nil, speed: 71, mix: (0.075, 0, 0.009))
    static let mini = model("gpt-5.6-mini", "GPT-5.6 mini", 0.4, 2, 0.04, nil, speed: 130, mix: (0.09, 0, 0.012))
    static let kimi = model("kimi-k3", "Kimi K3", 0.6, 2.5, 0.15, nil, speed: 58, mix: (0.11, 0, 0.012))
    static let grok = model("grok-build-1", "Grok Build 1", 0.5, 2, 0.05, nil, speed: 95, mix: (0.08, 0, 0.01))

    private static func model(_ id: String, _ name: String, _ input: Double, _ output: Double, _ read: Double,
                              _ write: Double?, speed: Double,
                              mix: (input: Double, write: Double, output: Double)) -> Model {
        Model(id: id, name: name,
              price: ModelPrice(input: input, output: output, cacheRead: read, cacheWrite: write, name: name),
              speed: speed, mix: mix)
    }

    static func ledgers(now: Date) -> [SpendAgent: UsageLedger] {
        [
            .claudeCode: ledger(seed: 11, now: now, days: 335, daily: 62, models: [(opus, 0.68), (sonnet, 0.24), (haiku, 0.08)],
                                projects: [("harbor", "Offline sync"), ("atlas-web", "Checkout redesign"), ("kiln", "Release notes")]),
            .codex: ledger(seed: 23, now: now, days: 290, daily: 31, models: [(sol, 0.82), (mini, 0.18)],
                           projects: [("harbor", "Migration tests"), ("atlas-web", "Search filters")]),
            .openCode: ledger(seed: 37, now: now, days: 160, daily: 12, models: [(kimi, 0.6), (sonnet, 0.4)],
                              projects: [("notes", "Markdown export")]),
            .devinCLI: ledger(seed: 41, now: now, days: 75, daily: 5, models: [(sonnet, 1)],
                              projects: [("atlas-web", "Accessibility pass")]),
            .grok: ledger(seed: 59, now: now, days: 48, daily: 3, models: [(grok, 1)],
                          projects: [("kiln", "Shader cleanup")]),
        ]
    }

    /// Repeatable noise in 0..<1.
    private struct Noise {
        var state: UInt64
        mutating func next() -> Double {
            state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            return Double(state >> 33) / Double(UInt64(1) << 31)
        }
    }

    /// `daily` is a busy weekday's millions of tokens towards the end of the record.
    private static func ledger(seed: UInt64, now: Date, days count: Int, daily: Double, models: [(Model, Double)],
                               projects: [(name: String, title: String)]) -> UsageLedger {
        let calendar = Calendar.current
        let today = calendar.startOfDay(for: now)
        // How the working day fills up, hour by hour from 8:00.
        let shape: [Double] = [0.3, 0.9, 1.3, 1.2, 0.5, 0.8, 1.4, 1.5, 1.2, 0.8, 0.4, 0.3, 0.6, 0.7, 0.4]
        var noise = Noise(state: seed)
        var days: [LedgerDay] = []
        var slots: [UsageLedger.Slot] = []
        var sessions: [UsageLedger.Session] = []

        for index in 0..<count {
            let date = calendar.date(byAdding: .day, value: index - count + 1, to: today)!
            let weekend = calendar.isDateInWeekend(date)
            let growth = 0.35 + 0.65 * Double(index) / Double(count)
            let swing = 0.35 + 1.1 * noise.next()
            let rests = noise.next() < (weekend ? 0.55 : 0.05) && index < count - 9
            let amount = rests ? 0 : daily * growth * swing * (weekend ? 0.25 : 1)
            let project = projects[Int(noise.next() * Double(projects.count)) % projects.count]

            var daySlots: [UsageLedger.Slot] = []
            var tallies: [String: TokenTally] = [:]
            for (hour, weight) in shape.enumerated() {
                for quarter in 0..<4 {
                    let start = date.addingTimeInterval(Double(8 + hour) * 3_600 + Double(quarter) * 900)
                    let draw = noise.next()
                    guard amount > 0, start < now.addingTimeInterval(-600), draw > 0.45 else { continue }
                    var slot = UsageLedger.Slot(start: start, tokens: 0, cost: 0)
                    var tokens = 0, cost = 0.0
                    for (model, share) in models {
                        let total = amount * 1_000_000 * weight * draw / 26 * share * (0.6 + 0.8 * noise.next())
                        let input = Int(total * model.mix.input), write = Int(total * model.mix.write)
                        let output = Int(total * model.mix.output * (0.8 + 0.4 * noise.next()))
                        let tally = TokenTally(input: input, cacheWrite: write,
                                               cacheRead: max(Int(total) - input - write - output, 0), output: output)
                        guard tally.total > 0 else { continue }
                        slot.models[model.id] = tally
                        slot.modelCosts[model.id] = tally.cost(at: model.price)
                        slot.timings[model.id] = ReplyTiming(
                            outputTokens: 4 * 900, seconds: 4 * 900 / (model.speed * (0.85 + 0.3 * noise.next())),
                            replies: 4, firstTokenSeconds: 4 * (1.6 + 1.4 * noise.next()), firstTokenTurns: 4)
                        tokens += tally.total
                        cost += tally.cost(at: model.price)
                        tallies[model.id] = (tallies[model.id] ?? TokenTally()) + tally
                    }
                    guard tokens > 0 else { continue }
                    daySlots.append(UsageLedger.Slot(start: slot.start, tokens: tokens, cost: cost, models: slot.models,
                                                     timings: slot.timings, modelCosts: slot.modelCosts))
                }
            }

            var day = LedgerDay(date: date, tokens: daySlots.reduce(0) { $0 + $1.tokens },
                                cost: daySlots.reduce(0) { $0 + $1.cost }, unpricedTokens: 0,
                                models: tallies.mapValues(\.total),
                                tally: tallies.values.reduce(TokenTally(), +))
            day.modelTallies = tallies
            for (model, _) in models {
                if let tally = tallies[model.id] { day.modelCosts[model.id] = tally.costBreakdown(at: model.price) }
            }
            days.append(day)
            slots += daySlots
            if let first = daySlots.first, let last = daySlots.last {
                sessions.append(UsageLedger.Session(
                    id: "sample-\(seed)-\(index)", name: project.name, title: project.title,
                    project: UsageProject("/work/\(project.name)"), start: first.start, end: last.start,
                    tokens: day.tokens, cost: day.cost, slots: daySlots
                ))
            }
        }
        return UsageLedger(days: days, earliest: days.first?.date, unpricedModels: [],
                           modelNames: Dictionary(uniqueKeysWithValues: models.map { ($0.0.id, $0.0.name) }),
                           slots: slots, sessions: sessions)
    }
}
