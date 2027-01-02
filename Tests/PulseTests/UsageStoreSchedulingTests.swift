import Foundation
import Testing
@testable import Pulse

/// How `UsageStore` schedules its passes, driven through the `UsageServiceFactory`
/// seam with fake services: no network, no provider, a scratch cache file and a
/// clock the test moves. What each pass *says* about a provider is the
/// providers' tests; this is who is asked, when, and what is allowed to write.
@Suite("Usage store scheduling", .serialized)
@MainActor
struct UsageStoreSchedulingTests {
    /// Time the store reads, moved by the test. A lock rather than an actor
    /// because the store takes a plain closure.
    final class TestClock: @unchecked Sendable {
        private let lock = NSLock()
        private var current = Date()
        var now: Date { lock.withLock { current } }
        func advance(_ seconds: TimeInterval) { lock.withLock { current = current.addingTimeInterval(seconds) } }
    }

    /// Who was actually asked, in order, counted per account.
    final class Asks: @unchecked Sendable {
        private let lock = NSLock()
        private var log: [AccountKey] = []
        var all: [AccountKey] { lock.withLock { log } }
        var accounts: Set<AccountKey> { Set(all) }
        /// Records one ask and returns how many times this account has now
        /// been asked.
        func record(_ account: AccountKey) -> Int {
            lock.withLock {
                log.append(account)
                return log.filter { $0 == account }.count
            }
        }
    }

    /// Holds a fetch until the test lets it go.
    actor Gate {
        private(set) var isOpen = false
        private var waiting: [CheckedContinuation<Void, Never>] = []
        func wait() async {
            if isOpen { return }
            await withCheckedContinuation { waiting.append($0) }
        }
        func open() {
            isOpen = true
            waiting.forEach { $0.resume() }
            waiting.removeAll()
        }
    }

    /// Answers from memory. `answer` gets the account and how many times it
    /// has been asked, and may wait on a `Gate` to hold a pass in flight.
    final class FakeServices: UsageServiceFactory {
        let asks = Asks()
        var loadedKeys: [Provider] = []
        var warmed: [Provider] = []
        var cleared: [Provider] = []
        func prepareConsole(for provider: Provider) { warmed.append(provider) }
        func clearConsoleFlag(for provider: Provider) { cleared.append(provider) }
        var credits: () async -> CodexResetCreditsReading = { .init(summary: .unreported, expiring: nil) }
        func codexResetCredits() async -> CodexResetCreditsReading { await credits() }
        private let answer: @Sendable (AccountKey, Int) async -> ProviderUsage

        init(answer: @escaping @Sendable (AccountKey, Int) async -> ProviderUsage = { account, _ in
            UsageStoreSchedulingTests.reading(account, used: 0.2)
        }) {
            self.answer = answer
        }

        func storedKey(for provider: Provider) -> String? {
            loadedKeys.append(provider)
            return nil
        }

        func fetch(for account: AccountKey, key: String?) -> UsageFetch {
            let asks = asks, answer = answer
            return {
                let count = asks.record(account)
                return await answer(account, count)
            }
        }
    }

    nonisolated static func reading(_ account: AccountKey, used: Double) -> ProviderUsage {
        ProviderUsage(
            account: account,
            windows: [UsageWindow(
                id: "five-hour", kind: .fiveHour, scope: nil,
                usedFraction: used, windowSeconds: 18_000, resetsAt: nil
            )],
            observedAt: Date(),
            state: .live,
            plan: nil,
            creditBalance: nil
        )
    }

    static let kiro = AccountKey(.kiro)
    static let cursor = AccountKey(.cursor)
    static let antigravity = AccountKey(.antigravity)

    /// A store over fake services, a scratch cache and a movable clock, with
    /// Kiro and Cursor on the rail and Antigravity off it.
    private func makeStore(
        _ services: FakeServices,
        clock: TestClock = TestClock(),
        extra: ExtraAccount? = nil
    ) -> UsageStore {
        let scratch = FileManager.default.temporaryDirectory
            .appending(path: "pulse-scheduling-\(UUID().uuidString).json")
        var enabled: Set<String> = [Provider.kiro.rawValue, Provider.cursor.rawValue]
        if let extra { enabled.insert(extra.id) }
        let settings = AppSettings(
            enabledAccounts: enabled,
            extraAccounts: extra.map { [$0] } ?? [],
            readsTokenSpend: false
        )
        return UsageStore(
            settings: settings,
            services: services,
            cache: UsageCache(file: scratch),
            clock: { clock.now }
        )
    }

    /// Polls for something that happens on another task. Fails the test rather
    /// than hanging it.
    private func until(_ what: String = "", _ condition: () -> Bool) async {
        for _ in 0..<500 {
            if condition() { return }
            try? await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("Timed out waiting for \(what)")
    }

    /// Lets anything still on its way happen, so "nothing more was asked" is
    /// a statement about something rather than about not having waited.
    private func settle() async { try? await Task.sleep(for: .milliseconds(150)) }

    @Test("A pass asks the accounts on the rail and no others")
    func disabledProvidersAreNotFetched() async {
        let services = FakeServices()
        let store = makeStore(services)
        defer { store.stop() }

        store.refresh()
        await until("the pass") { !store.isRefreshing }

        #expect(services.asks.all.count == 2)
        #expect(services.asks.accounts == [Self.kiro, Self.cursor])
        #expect(Set(store.diagnostics.keys) == [Self.kiro.id, Self.cursor.id])
        // The one switched off keeps what it was seeded with.
        #expect(store.diagnostics[Self.antigravity.id] == nil)
        #expect(store.usage(for: Self.antigravity).state == .unavailable(.loading))
        #expect(store.usage(for: Self.kiro).state == .live)
    }

    @Test("Refreshing a switched-off account from its pane asks nothing")
    func disabledAccountIsNotFetchedOnItsOwn() async {
        let services = FakeServices()
        let store = makeStore(services)
        defer { store.stop() }

        store.refresh(Self.antigravity)
        #expect(!store.isRefreshing)
        await settle()

        #expect(services.asks.all.isEmpty)
        #expect(store.diagnostics.isEmpty)
    }

    @Test("A single-account refresh asks that account alone and starts no full pass")
    func singleRefreshIsNotAPass() async {
        let services = FakeServices()
        let store = makeStore(services)
        defer { store.stop() }

        store.refresh(Self.kiro)
        // The ring says so for the account clicked and for no other.
        #expect(store.isRefreshing(Self.kiro))
        #expect(!store.isRefreshing(Self.cursor))
        await until("the refresh") { !store.isRefreshing }
        await settle()

        #expect(services.asks.all == [Self.kiro])
        #expect(Set(store.diagnostics.keys) == [Self.kiro.id])
        #expect(store.usage(for: Self.cursor).state == .unavailable(.loading))
    }

    @Test("A pass asks added accounts only after the primary ones have answered")
    func addedAccountsFollowThePrimaries() async {
        let gate = Gate()
        let extra = ExtraAccount(provider: .claudeCode, slot: "second", label: "Second")
        let services = FakeServices { account, _ in
            if account.isPrimary { await gate.wait() }
            return Self.reading(account, used: 0.3)
        }
        let store = makeStore(services, extra: extra)
        defer { store.stop() }

        store.refresh()
        await until("the primaries") { services.asks.accounts == [Self.kiro, Self.cursor] }
        await settle()
        #expect(!services.asks.accounts.contains(extra.key))

        await gate.open()
        await until("the added account") { services.asks.accounts.contains(extra.key) }
        await until("the pass") { !store.isRefreshing }
        #expect(store.usage(for: extra.key).state == .live)
    }

    @Test("Switching accounts off during a pass drops replies and skips waiting accounts and programs")
    func disabledDuringPass() async {
        let (defaults, cleanup) = TestDefaults.make("disabledDuringPass")
        defer { cleanup() }
        let gate = Gate()
        let extra = ExtraAccount(provider: .claudeCode, slot: "second", label: "Second")
        let folder = FileManager.default.temporaryDirectory
        let program = PulseExtension(id: "fake", name: "Fake", directory: folder,
                                     executable: folder.appending(path: "unused"), timeout: 5)
        let settings = AppSettings(isPanelVisible: false,
                                   enabledAccounts: [Self.kiro.id, Self.cursor.id, extra.id, program.account.id],
                                   extraAccounts: [extra], defaults: defaults)
        settings.extensions = [program]
        let file = folder.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let cache = UsageCache(file: file)
        let services = FakeServices { account, _ in
            await gate.wait()
            return Self.reading(account, used: 0.3)
        }
        let store = UsageStore(settings: settings, services: services, cache: cache)
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        store.refresh()
        await until("the primaries") { services.asks.all.count == 2 }
        settings.enabledAccounts = [Self.kiro.id]
        await gate.open()
        await until("the queued pass") { !store.isRefreshing }
        #expect(services.asks.accounts == [Self.kiro, Self.cursor])
        #expect(Set(store.diagnostics.keys) == [Self.kiro.id])
        for account in [Self.cursor, extra.key, program.account] {
            #expect(await cache.lastReading(for: account) == nil)
        }
    }

    @Test("Switching off and back on disowns the old reply even if the replacement fails",
          arguments: [true, false])
    func disabledThenEnabled(fullPass: Bool) async {
        let (defaults, cleanup) = TestDefaults.make("reenabled")
        defer { cleanup() }
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [Self.kiro.id, Self.cursor.id],
                                   defaults: defaults)
        let gate = Gate()
        let services = FakeServices { account, count in
            if count == 1 {
                await gate.wait()
                return Self.reading(account, used: 0.8)
            }
            return .unavailable(account, reason: .unreachable)
        }
        let file = FileManager.default.temporaryDirectory.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = UsageStore(settings: settings, services: services, cache: UsageCache(file: file))
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        if fullPass { store.refresh() } else { store.refresh(Self.kiro) }
        await until("original request") { services.asks.accounts.contains(Self.kiro) }
        settings.setEnabled(false, for: Self.kiro)
        #expect(!settings.isEnabled(Self.kiro))
        settings.setEnabled(true, for: Self.kiro)
        await gate.open()
        await until("new pass") { !store.isRefreshing }
        #expect(services.asks.all.filter { $0 == Self.kiro }.count == 2)
        #expect(store.usage(for: Self.kiro).state == .unavailable(.unreachable))
    }

    @Test("A Codex credit reply from before disable cannot fill the card after re-enabling")
    func disabledCodexCredits() async {
        let (defaults, cleanup) = TestDefaults.make("codexCredits")
        defer { cleanup() }
        let account = AccountKey(.codex)
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [account.id, Self.kiro.id], defaults: defaults)
        settings.setCardPart(.resetCredits, shown: true, for: account)
        let old = Gate(), replacement = Gate()
        let services = FakeServices()
        var started = 0
        var finished = 0
        services.credits = {
            started += 1
            let number = started
            await (number == 1 ? old : replacement).wait()
            finished += 1
            return .init(summary: .available(count: number, nextExpiry: nil), expiring: [])
        }
        let file = FileManager.default.temporaryDirectory.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = UsageStore(settings: settings, services: services, cache: UsageCache(file: file))
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        store.refreshCodexResetCredits()
        await until("first credit request") { started == 1 }
        settings.setEnabled(false, for: account)
        settings.setEnabled(true, for: account)
        await old.open()
        await until("old credit reply") { finished == 1 }
        #expect(store.codexResetCredits == nil)
        await replacement.open()
        await until("new credit reply") { store.codexResetCredits != nil && !store.isRefreshing }
        #expect(store.codexResetCredits == .available(count: 2, nextExpiry: nil))
    }

    @Test("A failed fetch may reuse the same login's figures but never a previous route's")
    func sourceSwitch() async {
        let (defaults, cleanup) = TestDefaults.make("sourceSwitch")
        defer { cleanup() }
        let account = AccountKey(.grokBot)
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [account.id], defaults: defaults)
        settings.setSource(.pulseSignIn, for: account)
        let file = FileManager.default.temporaryDirectory.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let services = FakeServices { account, count in
            count == 1 ? Self.reading(account, used: 0.31) : .unavailable(account, reason: .unreachable)
        }
        let store = UsageStore(settings: settings, services: services, cache: UsageCache(file: file))
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        store.refresh()
        await until("first login") { !store.isRefreshing }
        store.refresh()
        await until("same login offline") { !store.isRefreshing }
        #expect(store.usage(for: account).state == .stale)
        settings.setSource(.savedLogin, for: account)
        #expect(store.usage(for: account).windows.isEmpty)
        #expect(store.diagnostics[account.id] == nil)
        await until("new login offline") { services.asks.all.count >= 3 && !store.isRefreshing }
        #expect(store.usage(for: account).state == .unavailable(.unreachable))
        #expect(await UsageCache(file: file).lastReading(for: account) == nil)
    }

    @Test("Two gateway moves during a refresh discard the old peak and preserve the other slot")
    func gatewaySwitch() async {
        let (defaults, cleanup) = TestDefaults.make("gatewaySwitch")
        defer { cleanup() }
        let primary = AccountKey(.newAPI)
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [primary.id], defaults: defaults)
        let moved = settings.addAccount(.newAPI, label: "Test")
        settings.setServerAddress("https://first.example", for: moved)
        let gate = Gate()
        let services = FakeServices { account, count in
            if count == 2, account == moved { await gate.wait() }
            var response = Self.reading(account, used: 0)
            response.windows = []
            let amount: Double = count == 1 ? 100 : count == 2 ? 80 : 25
            response.creditRemaining = .init(amount: amount, currency: "USD")
            return response
        }
        let file = FileManager.default.temporaryDirectory.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = UsageStore(settings: settings, services: services, cache: UsageCache(file: file))
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        store.refresh()
        await until("first gateway") { !store.isRefreshing }
        #expect(store.usage(for: moved).windows.first?.balanceDenominator?.amount == 100)
        store.refresh()
        await until("old gateway in flight") { services.asks.all.filter { $0 == moved }.count == 2 }
        settings.setServerAddress("https://second.example", for: moved)
        settings.setServerAddress("https://third.example", for: moved)
        #expect(store.loginRevision(for: moved) == 2)
        #expect(store.loginRevision(for: primary) == 0)
        #expect(store.diagnostics[moved.id] == nil)
        await gate.open()
        await until("final gateway") { !store.isRefreshing }
        #expect(services.asks.all.filter { $0 == moved }.count == 3)
        #expect(services.asks.all.filter { $0 == primary }.count == 2)
        #expect(store.usage(for: moved).windows.first?.balanceDenominator?.amount == 25)
        #expect(store.usage(for: primary).windows.first?.balanceDenominator?.amount == 100)
        #expect(await UsageCache(file: file).lastReading(for: moved)?.creditRemaining?.amount == 25)
    }

    @Test("A console edit preserves a key's balance peak but clears a console's own peak",
          arguments: [UsageRoute.endpoint, .webSession])
    func consoleBalanceChange(route: UsageRoute) async throws {
        let (defaults, cleanup) = TestDefaults.make("consoleBalanceChange")
        defer { cleanup() }
        let account = AccountKey(.deepSeek)
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [account.id], defaults: defaults)
        settings.setBalanceBasis(.sinceTopUp, for: account)
        let services = FakeServices { account, count in
            let amount: Double = count == 1 ? 100 : 40
            return ProviderUsage(account: account, windows: [], observedAt: Date(), state: .live, plan: nil,
                                 creditBalance: "\(amount)", creditRemaining: .init(amount: amount, currency: "CNY"),
                                 origin: count == 1 ? route : .endpoint)
        }
        let file = URL.temporaryDirectory.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = UsageStore(settings: settings, services: services, cache: UsageCache(file: file))
        defer { store.stop() }
        store.refresh()
        await until("initial balance") { !store.isRefreshing }
        #expect(store.usage(for: account).origin == route)
        #expect(await UsageCache(file: file).lastReading(for: account)?.origin == route)
        store.consoleSessionChanged(for: account)
        #expect(store.loginRevision(for: account) == 1)
        await until("console changed") { !store.isRefreshing }
        let window = try #require(store.usage(for: account).windows.first)
        #expect(window.balanceDenominator?.amount == (route == .endpoint ? 100 : 40))
        #expect(window.usedFraction == (route == .endpoint ? 0.6 : 0))
    }

    @Test("Changing the auxiliary console keeps Go's key history and warnings until the new console answers")
    func consoleFallbackAfterEdit() async throws {
        let (defaults, cleanup) = TestDefaults.make("consoleFallbackAfterEdit")
        defer { cleanup() }
        let account = AccountKey(.openCodeGo)
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [account.id], defaults: defaults)
        let folder = URL.temporaryDirectory.appending(path: "pulse-\(UUID())")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let memoryFile = folder.appending(path: "alerts.json")
        var seeded = AlertMemory()
        seeded.accounts[account.id] = .init(windows: ["five-hour": .init(announced: 80)])
        try JSONEncoder().encode(seeded).write(to: memoryFile)
        let alerts = UsageAlerts(settings: settings, file: memoryFile, outageFile: folder.appending(path: "outages.json"),
                                 reminderFile: folder.appending(path: "reminders.json"))
        let services = FakeServices { account, count in
            if count == 2 { return .unavailable(account, reason: .unreachable) }
            var reading = Self.reading(account, used: count == 1 ? 0.8 : 0.2)
            // Like the real service, only the console sets an explicit origin.
            if count == 3 { reading.origin = .webSession }
            return reading
        }
        let cache = UsageCache(file: folder.appending(path: "readings.json"))
        let store = UsageStore(settings: settings, alerts: alerts, services: services, cache: cache)
        defer { store.stop() }
        store.refresh()
        await until("key quota") { !store.isRefreshing }
        let window = try #require(store.usage(for: account).windows.first)
        func history() -> [Double] {
            store.quotaHistory.series(for: account, window: window, span: .week).points.map(\.usedFraction)
        }
        store.consoleSessionChanged(for: account)
        await until("failed refresh after edit") { !store.isRefreshing }
        #expect(store.loginRevision(for: account) == 1)
        #expect(store.usage(for: account).origin == .endpoint)
        #expect(alerts.memory == seeded)
        #expect(history() == [0.8])
        store.refresh()
        await until("console quota") { !store.isRefreshing }
        #expect(store.usage(for: account).origin == .webSession)
        #expect(await cache.lastReading(for: account)?.origin == .webSession)
        #expect(alerts.memory.accounts[account.id] == nil)
        #expect(history() == [0.2])
    }

    @Test("Before a live reply only a pinned key can keep the old endpoint cache across console replacement",
          arguments: [UsageSource.apiKey, .automatic, .browserSession])
    func consoleEditBeforeFirstReply(source: UsageSource) async throws {
        let (defaults, cleanup) = TestDefaults.make("consoleEditBeforeFirstReply")
        defer { cleanup() }
        let account = AccountKey(.openCodeGo)
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [account.id], defaults: defaults)
        settings.setSource(source, for: account)
        let file = URL.temporaryDirectory.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let cache = UsageCache(file: file)
        _ = await cache.reconciled(Self.reading(account, used: 0.3))
        #expect(await cache.lastReading(for: account)?.origin == .endpoint)
        let gate = Gate()
        let services = FakeServices { account, count in
            if count == 1 {
                await gate.wait()
                return Self.reading(account, used: 0.9)
            }
            return .unavailable(account, reason: .unreachable)
        }
        let store = UsageStore(settings: settings, services: services, cache: cache)
        defer { store.stop() }
        store.refresh()
        await until("old request") { services.asks.all == [account] }
        store.consoleSessionChanged(for: account)
        await gate.open()
        await until("new request") { !store.isRefreshing }
        #expect(services.asks.all == [account, account])
        let expected: Double? = source == .apiKey ? 0.3 : nil
        #expect(store.usage(for: account).windows.first?.usedFraction == expected)
        #expect(await UsageCache(file: file).lastReading(for: account)?.windows.first?.usedFraction == expected)
    }

    @Test("A queued timer covers other accounts without rerunning the edited gateway or extension")
    func timerBehindSettings() async {
        let (defaults, cleanup) = TestDefaults.make("timerBehindSettings")
        defer { cleanup() }
        let folder = URL.temporaryDirectory
        let program = PulseExtension(id: "sample", name: "Sample", directory: folder,
                                     executable: folder.appending(path: "unused"), timeout: 5)
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [Self.kiro.id, program.account.id],
                                   defaults: defaults)
        settings.extensions = [program]
        let gateway = settings.addAccount(.newAPI, label: "Gateway")
        let gate = Gate()
        let services = FakeServices { account, _ in
            await gate.wait()
            return Self.reading(account, used: 0.1)
        }
        let file = folder.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = UsageStore(settings: settings, services: services, cache: UsageCache(file: file))
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        store.refresh(program.account)
        await until("in-flight extension") { services.asks.all == [program.account] }
        store.refresh(dueOnly: true)
        settings.setBalanceBudget(20, for: gateway)
        settings.setBalanceBudget(30, for: program.account)
        await gate.open()
        await until("settings and timer drained") { !store.isRefreshing }
        #expect(services.asks.all.filter { $0 == gateway }.count == 1)
        #expect(services.asks.all.filter { $0 == program.account }.count == 2)
        #expect(services.asks.all.filter { $0 == Self.kiro }.count == 1)
        store.refresh(dueOnly: true)
        await until("next independent tick") { !store.isRefreshing }
        #expect(services.asks.all.filter { $0 == gateway }.count == 2)
        #expect(services.asks.all.filter { $0 == program.account }.count == 3)
        #expect(services.asks.all.filter { $0 == Self.kiro }.count == 1)
    }

    @Test("Visibility, pins and cadence issue no requests; enabling and saving touch only the chosen account")
    func scopedChanges() async {
        let (defaults, cleanup) = TestDefaults.make("scopedChanges")
        defer { cleanup() }
        let deep = AccountKey(.deepSeek), go = AccountKey(.openCodeGo)
        let settings = AppSettings(enabledAccounts: [deep.id, Self.kiro.id], defaults: defaults)
        let services = FakeServices()
        let file = FileManager.default.temporaryDirectory.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = UsageStore(settings: settings, activity: AgentActivityMonitor(readStates: { _ in [:] }),
                               services: services, cache: UsageCache(file: file))
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        settings.setPinnedWindow("weekly", for: Self.kiro)
        settings.isPanelVisible = false
        settings.refreshInterval = .fiveMinutes
        settings.isPanelVisible = true
        #expect(store.currentInterval == 300)
        #expect(!store.isRefreshing)
        #expect(services.warmed.isEmpty)
        #expect(services.loadedKeys.isEmpty)
        settings.setEnabled(true, for: go)
        await until("new account") { !store.isRefreshing }
        #expect(services.asks.all == [go])
        #expect(services.warmed == [.openCodeGo])
        settings.setEnabled(false, for: go)
        settings.setBalanceBudget(56, for: go)
        #expect(services.cleared == [.openCodeGo])
        #expect(!store.isRefreshing)
        store.loadAPIKeys(for: deep)
        #expect(services.warmed == [.openCodeGo, .deepSeek])
        #expect(services.loadedKeys == [.openCodeGo, .deepSeek])
        #expect(services.asks.all == [go])
    }

    @Test("Removing the last extension fences its response even when the same manifest reappears")
    func onlyExtensionRemoved() async {
        let (defaults, cleanup) = TestDefaults.make("onlyExtension")
        defer { cleanup() }
        let folder = FileManager.default.temporaryDirectory
        let program = PulseExtension(id: "example", name: "Sample", directory: folder,
                                     executable: folder.appending(path: "unused"), timeout: 5)
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [program.account.id], defaults: defaults)
        let scan = ExtensionCatalog.Scan(extensions: [program])
        settings.apply(scan)
        let gate = Gate()
        let services = FakeServices { account, count in
            if count == 1 {
                await gate.wait()
                return Self.reading(account, used: 0.9)
            }
            return .unavailable(account, reason: .unreachable)
        }
        let file = folder.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = UsageStore(settings: settings, services: services, cache: UsageCache(file: file))
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        store.refresh()
        await until("extension launched") { services.asks.all == [program.account] }
        settings.apply(ExtensionCatalog.Scan())
        #expect(settings.needsProviderSelection)
        settings.apply(scan)
        await gate.open()
        await until("fresh extension") { !store.isRefreshing }
        #expect(services.asks.all == [program.account, program.account])
        #expect(store.usage(for: program.account).state == .unavailable(.unreachable))
    }

    @Test("Queued edits coalesce and leave unrelated primaries, extra accounts and extensions alone")
    func queuedSettingsChanges() async {
        let (defaults, cleanup) = TestDefaults.make("queuedEdits")
        defer { cleanup() }
        let deep = AccountKey(.deepSeek)
        let extra = ExtraAccount(provider: .codex, slot: "other", label: "Other")
        let folder = FileManager.default.temporaryDirectory
        let program = PulseExtension(id: "example", name: "Sample", directory: folder,
                                     executable: folder.appending(path: "unused"), timeout: 5)
        let settings = AppSettings(isPanelVisible: false,
                                   enabledAccounts: [Self.kiro.id, Self.cursor.id, deep.id, extra.id, program.account.id],
                                   extraAccounts: [extra], defaults: defaults)
        settings.extensions = [program]
        let gate = Gate()
        let services = FakeServices { account, _ in
            await gate.wait()
            return Self.reading(account, used: 0.1)
        }
        let file = folder.appending(path: "pulse-\(UUID()).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = UsageStore(settings: settings, services: services, cache: UsageCache(file: file))
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        store.refresh(Self.kiro)
        await until("blocked click") { services.asks.all == [Self.kiro] }
        settings.setBalanceBudget(50, for: deep)
        settings.setBalanceBudget(60, for: deep)
        settings.setLowBalanceAlert(5, for: deep)
        settings.setLowBalanceAlert(5, for: Self.cursor)
        settings.setEnabled(false, for: Self.cursor)
        await gate.open()
        await until("coalesced edits") { !store.isRefreshing }
        #expect(services.asks.all == [Self.kiro, deep])
    }

    @Test("A timer tick queued behind a ring click still checks which primaries are due")
    func queuedTimer() async {
        let services = FakeServices()
        let store = makeStore(services)
        defer { store.stop() }
        store.refresh()
        await until("first pass") { !store.isRefreshing }
        store.refresh(Self.kiro)
        store.refresh(dueOnly: true)
        await until("queued timer") { !store.isRefreshing }
        #expect(Array(services.asks.all.dropFirst(2)) == [Self.kiro])
    }

    @Test("A first ring click covers only its own primary when the timer fires during the request")
    func queuedTimerDuringFirstClick() async {
        let services = FakeServices()
        let store = makeStore(services)
        defer { store.stop() }
        store.refresh(Self.kiro)
        store.refresh(dueOnly: true)
        await until("queued timer after first click") { !store.isRefreshing }
        #expect(services.asks.all == [Self.kiro, Self.cursor])
    }

    @Test("Replacing an extra login discards old samples and a late reply from either refresh path",
          arguments: [true, false])
    func replacedLogin(fullPass: Bool) async throws {
        let extra = ExtraAccount(provider: .codex, slot: "second", label: "Second")
        let gate = Gate()
        let services = FakeServices { account, count in
            if account == extra.key, count == 1 { await gate.wait() }
            return Self.reading(account, used: count == 1 ? 0.8 : 0.2)
        }
        let store = makeStore(services, extra: extra)
        defer { store.stop() }
        let old = Self.reading(extra.key, used: 0.7)
        let window = try #require(old.windows.first)
        func amounts() -> [Double] {
            store.quotaHistory.series(for: extra.key, window: window, span: .week).points.map(\.usedFraction)
        }
        store.quotaHistory.observe(old, as: extra.key)
        #expect(amounts() == [0.7])
        if fullPass { store.refresh() } else { store.refresh(extra.key) }
        await until("old credentials in flight") { services.asks.accounts.contains(extra.key) }
        store.resetReading(for: extra.key)
        #expect(amounts().isEmpty)
        await gate.open()
        await until("replacement refresh") {
            services.asks.all.filter { $0 == extra.key }.count == 2 && !store.isRefreshing
        }
        #expect(amounts() == [0.2])
    }

    @Test("A pass asked for while one is in flight is not run alongside it, and runs once after")
    func passInFlightIsNotDoubled() async {
        let gate = Gate()
        let services = FakeServices { account, count in
            if count == 1 { await gate.wait() }
            return Self.reading(account, used: 0.2)
        }
        let store = makeStore(services)
        defer { store.stop() }

        store.refresh()
        await until("the first pass") { services.asks.all.count == 2 }
        // Three more asks while it is held: none of them starts a request.
        store.refresh()
        store.refresh()
        store.refresh(dueOnly: true)
        await settle()
        #expect(services.asks.all.count == 2)

        await gate.open()
        await until("the queued pass") { services.asks.all.count == 4 && !store.isRefreshing }
        await settle()
        // They collapse into one pass, not three.
        #expect(services.asks.all.count == 4)
    }

    @Test("An account refresh asked for mid-pass waits its turn")
    func accountRefreshWaitsForThePass() async {
        let gate = Gate()
        let services = FakeServices { account, count in
            if count == 1 { await gate.wait() }
            return Self.reading(account, used: 0.2)
        }
        let store = makeStore(services)
        defer { store.stop() }

        store.refresh()
        await until("the first pass") { services.asks.all.count == 2 }
        store.refresh(Self.kiro)
        await settle()
        #expect(services.asks.all.count == 2)

        await gate.open()
        await until("the queued refresh") { services.asks.all.count == 3 && !store.isRefreshing }
        await settle()
        #expect(services.asks.all.count == 3)
        #expect(services.asks.all.last == Self.kiro)
    }

    @Test("A whole pass queued behind one in flight covers the account refreshes queued with it")
    func queuedPassSupersedesQueuedAccounts() async {
        let gate = Gate()
        let services = FakeServices { account, count in
            if count == 1 { await gate.wait() }
            return Self.reading(account, used: 0.2)
        }
        let store = makeStore(services)
        defer { store.stop() }

        store.refresh()
        await until("the first pass") { services.asks.all.count == 2 }
        store.refresh(Self.kiro)
        store.refresh()

        await gate.open()
        await until("the queued pass") { services.asks.all.count == 4 && !store.isRefreshing }
        await settle()
        // Four: the two passes. Not five: the account refresh is not run again.
        #expect(services.asks.all.count == 4)
    }

    @Test("Within the ceiling a pass is still in flight, and a new one waits")
    func insideTheCeiling() async {
        let clock = TestClock()
        let gate = Gate()
        let services = FakeServices { account, count in
            if count == 1 { await gate.wait() }
            return Self.reading(account, used: 0.2)
        }
        let store = makeStore(services, clock: clock)
        defer { store.stop() }

        store.refresh()
        await until("the first pass") { services.asks.all.count == 2 }
        clock.advance(UsageStore.passCeiling - 1)
        store.refresh()
        await settle()
        #expect(services.asks.all.count == 2)
        await gate.open()
        await until("the first pass to finish") { !store.isRefreshing }
    }

    @Test("Switching cores twice discards preceding passes before they reach the panel or cache")
    func coreSwitchDuringRefresh() async {
        let (defaults, cleanup) = TestDefaults.make("SwitchDuringRefresh")
        defer { cleanup() }
        let file = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: file) }
        let cache = UsageCache(file: file, prepare: {})
        let gate = Gate()
        let services = FakeServices { account, count in
            if count < 3 { await gate.wait() }
            return Self.reading(account, used: count < 3 ? 0.9 : 0.1)
        }
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [Self.kiro.id], defaults: defaults)
        let store = UsageStore(settings: settings, services: services, cache: cache)
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        store.refresh()
        await until("initial fetch") { services.asks.all.count == 1 }
        settings.usesRustCore = false
        await until("Swift fetch") { services.asks.all.count == 2 }
        settings.usesRustCore = true
        await until("Rust fetch") { services.asks.all.count == 3 && !store.isRefreshing }
        await gate.open()
        await settle()
        #expect(services.asks.all.count == 3)
        #expect(store.usage(for: Self.kiro).windows.first?.usedFraction == 0.1)
        let cached = await cache.lastReading(for: Self.kiro)
        #expect(cached?.windows.first?.usedFraction == 0.1)
    }

    @Test("Switching cores does not cut off a request already sent: a login may be being renewed")
    func coreSwitchLetsRequestsFinish() async {
        let (defaults, cleanup) = TestDefaults.make("SwitchFinishes")
        defer { cleanup() }
        let file = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: file) }
        let gate = Gate(), cutOff = Gate(), finished = Gate()
        let services = FakeServices { account, count in
            if count == 1 {
                await gate.wait()
                if Task.isCancelled { await cutOff.open() }
                await finished.open()
            }
            return Self.reading(account, used: 0.1)
        }
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [Self.kiro.id], defaults: defaults)
        let store = UsageStore(settings: settings, services: services, cache: UsageCache(file: file, prepare: {}))
        defer { store.stop() }
        settings.onChange = { [weak store] in store?.settingsChanged($0) }
        store.refresh()
        await until("initial fetch") { services.asks.all.count == 1 }
        settings.usesRustCore = false
        await until("second fetch") { services.asks.all.count == 2 && !store.isRefreshing }
        await gate.open()
        await finished.wait()
        #expect(await !cutOff.isOpen)
    }

    @Test("A pass past the ceiling is given up on, the next runs, and the ghost's late answer is not written")
    func pastTheCeiling() async {
        let clock = TestClock()
        let gate = Gate()
        // The first request for each account hangs, and answers 90% when it is
        // finally let go. Every later one answers 10% at once.
        let services = FakeServices { account, count in
            if count == 1 {
                await gate.wait()
                return Self.reading(account, used: 0.9)
            }
            return Self.reading(account, used: 0.1)
        }
        let store = makeStore(services, clock: clock)
        defer { store.stop() }

        store.refresh()
        await until("the first pass") { services.asks.all.count == 2 }

        clock.advance(UsageStore.passCeiling + 1)
        store.refresh()
        await until("the second pass") { services.asks.all.count == 4 && !store.isRefreshing }
        #expect(store.usage(for: Self.kiro).windows.first?.usedFraction == 0.1)

        // The abandoned pass finally hears back. It must not undo the answer
        // that has been on screen since.
        await gate.open()
        await settle()
        #expect(store.usage(for: Self.kiro).windows.first?.usedFraction == 0.1)
        #expect(store.usage(for: Self.cursor).windows.first?.usedFraction == 0.1)
        #expect(!store.isRefreshing)
        #expect(services.asks.all.count == 4)
    }

    @Test("A single-account refresh past the ceiling gives up on a pass that never came back")
    func accountRefreshPastTheCeiling() async {
        let clock = TestClock()
        let gate = Gate()
        let services = FakeServices { account, count in
            if count == 1 {
                await gate.wait()
                return Self.reading(account, used: 0.9)
            }
            return Self.reading(account, used: 0.2)
        }
        let store = makeStore(services, clock: clock)
        defer { store.stop() }

        store.refresh()
        await until("the first pass") { services.asks.all.count == 2 }
        clock.advance(UsageStore.passCeiling + 1)
        store.refresh(Self.kiro)
        await until("the account refresh") { services.asks.all.count == 3 && !store.isRefreshing }
        #expect(store.usage(for: Self.kiro).windows.first?.usedFraction == 0.2)

        // The pass that was given up on answers late and writes nothing: not
        // over the refresh, and not into the account that refresh never asked.
        await gate.open()
        await settle()
        #expect(store.usage(for: Self.kiro).windows.first?.usedFraction == 0.2)
        #expect(store.usage(for: Self.cursor).state == .unavailable(.loading))
        #expect(!store.isRefreshing)
    }

    @Test("Only the timer honours each account's cadence; anything else asks everyone")
    func dueOnlyIsTheTimers() async {
        let clock = TestClock()
        let services = FakeServices()
        let store = makeStore(services, clock: clock)
        defer { store.stop() }

        store.refresh()
        await until("the first pass") { !store.isRefreshing }
        #expect(services.asks.all.count == 2)

        // The timer, a moment later: nobody is due.
        store.refresh(dueOnly: true)
        await until("the timer's pass") { !store.isRefreshing }
        #expect(services.asks.all.count == 2)

        // Something happened — a setting, a wake: look now, whatever the cadence says.
        store.refresh()
        await until("the second pass") { !store.isRefreshing }
        #expect(services.asks.all.count == 4)

        // The timer again, once the slowest cadence has come round.
        clock.advance(AdaptiveRefresh.ceiling + 60)
        store.refresh(dueOnly: true)
        await until("the late timer pass") { !store.isRefreshing }
        #expect(services.asks.all.count == 6)
    }

    @Test("The loop is a one-shot timer between two and thirty minutes")
    func adaptiveTimerIsAOneShot() async throws {
        #expect(AdaptiveRefresh.floor == 120)
        #expect(AdaptiveRefresh.ceiling == 1_800)

        let services = FakeServices()
        let store = makeStore(services)
        defer { store.stop() }
        #expect(store.timer == nil)

        store.refresh()
        await until("the pass") { !store.isRefreshing }

        let timer = try #require(store.timer)
        #expect(timer.isValid)
        // Zero is what a timer that does not repeat reports.
        #expect(timer.timeInterval == 0)
        let wait = timer.fireDate.timeIntervalSinceNow
        #expect(wait > AdaptiveRefresh.floor - 5)
        #expect(wait <= AdaptiveRefresh.ceiling)
        #expect((AdaptiveRefresh.floor...AdaptiveRefresh.ceiling).contains(store.currentInterval))

        // Rescheduled after every pass: a new timer, and the old one is gone.
        store.refresh()
        await until("the second pass") { !store.isRefreshing }
        #expect(store.timer !== timer)
        #expect(!timer.isValid)
    }
}
