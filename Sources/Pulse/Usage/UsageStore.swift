// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import Foundation
import PulseRust
import Observation

/// Holds the current usage for every provider and keeps it refreshed.
///
/// Providers are fetched in different ways (network, Claude Code's status
/// line, a CLI, a local app's cache, a browser session), so each is refreshed
/// on its own terms rather than on one shared clock. The loop reschedules after
/// every pass instead of repeating on a fixed timer: on `.automatic` the wait
/// is worked out afresh from what `AdaptiveRefresh` can see.
@MainActor
@Observable
final class UsageStore {
    /// Keyed by account id rather than by provider: one of them can be signed
    /// in to more than once, and a reading belongs to the account it came from.
    private(set) var usage: [String: ProviderUsage] = [:]
    /// Only the primary starter accounts need windows before cache reconciliation.
    struct LiveWindows {
        let windows: [UsageWindow]
        let receivedAt: Date

        init?(_ raw: ProviderUsage, at date: Date) {
            guard raw.state == .live else { return nil }
            windows = raw.windows
            receivedAt = date
        }
    }

    private var starterReadings: [Provider: LiveWindows] = [:]
    private(set) var diagnostics: [String: ConnectionDiagnostic] = [:]
    private(set) var isRefreshing = false
    /// Nil while an automatic refresh is fetching every provider; otherwise
    /// the one provider the user explicitly asked to refresh from its ring.
    private var refreshingAccount: AccountKey?

    /// What the automatic interval currently works out to, so settings can
    /// show it rather than leaving it a black box.
    private(set) var currentInterval: TimeInterval = AdaptiveRefresh.floor

    private let settings: AppSettings
    private var networkProxy: NetworkProxySettings
    private var usesRustCore: Bool
    /// A slot can point at a different login without changing its account id.
    private struct Route: Equatable {
        let site: String?
        let source: UsageSource
        let address: String
    }
    private var routes: [AccountKey: Route]
    private var enabled: Set<AccountKey>
    private var loginRevisions: [AccountKey: Int] = [:]
    /// A console edit can leave the key's quota untouched. Only a live
    /// response confirms that route: old caches also labelled consoles as endpoints.
    private enum KeyQuota {
        case confirmed, consoleReplaced
    }
    private var keyQuotas: [AccountKey: KeyQuota] = [:]
    @ObservationIgnored private var cacheClears: [AccountKey: Task<Void, Never>] = [:]

    /// Lets a history view notice a replaced credential without reading it.
    func loginRevision(for account: AccountKey) -> Int { loginRevisions[account] ?? 0 }
    /// Posts notifications about the readings that land here. Nil in previews,
    /// which have no bundle to post from and nothing to say anyway.
    private let alerts: UsageAlerts?
    private let appServer = CodexAppServer()
    /// The one way a provider is asked, for the full pass and the per-account
    /// refresh alike. Production talks to the real providers; a test hands in
    /// a fake and drives the scheduling without any network.
    private let services: any UsageServiceFactory
    /// Where fetched readings are reconciled and banked. Injectable so a test
    /// writes a scratch file rather than the one the running app depends on.
    private let cache: UsageCache
    private let balances: BalanceBaselines
    private let deepSeekBalances: BalanceBaselines
    /// The store's clock, for the pass watchdog and the per-provider pacing.
    private let clock: () -> Date
    /// The loop's one timer. Readable so a test can see that it is a one-shot.
    private(set) var timer: Timer?
    /// Kept with the centre each was registered on: workspace notifications
    /// don't come from the default centre, and removing them there does
    /// nothing at all.
    private var observers: [(center: NotificationCenter, token: any NSObjectProtocol)] = []

    /// Keys read once per launch rather than once per refresh pass.
    private var apiKeys: [Provider: String] = [:]
    /// A provider asked for while another pass was in flight.
    ///
    /// Saving a key during the launch pass, or pressing Refresh while a pass ran,
    /// used to do nothing, and that pass had read the old key before it started.
    private var queued: Set<AccountKey> = []
    /// Settings edits share a background batch; they have no ring-click feedback.
    private var queuedSettings: Set<AccountKey> = []
    /// A whole pass asked for while one was running.
    private var queuedFullPass = false
    /// A delayed tick still owes one read to each added account and program
    /// that was not covered while the queue drained. Primaries check `askedAt`.
    private var queuedTimer: Set<AccountKey> = []
    /// When the pass in flight began, so one that never returns can be
    /// noticed rather than blocking every later attempt for ever.
    private var refreshStartedAt: Date?
    /// Which pass is the current one.
    ///
    /// **Releasing the guard is not the same as ending the pass.** A pass given
    /// up on still awaits its requests, and when they answer it writes into
    /// `usage` and clears flags that belong to a *different* pass. Measured: a
    /// ring clicked during a stall showed 90%, and six seconds later the
    /// abandoned pass put 5% back. Every write checks this first.
    private var generation = 0
    private var currentPass = 0
    @ObservationIgnored private var refreshTask: Task<Void, Never>?
    @ObservationIgnored private var coreSettling: Task<Void, Never>?
    /// Slots whose credential or site changed after this pass captured its fetches.
    private var invalidatedAccounts = Set<AccountKey>()
    /// When hovering last forced a refresh, and how long before it may again.
    private var lastLookRefresh: Date?
    private static let lookCooldown: TimeInterval = 30

    private var signals = AdaptiveRefresh.Signals()
    /// When each account was last **asked**, not when it last answered.
    ///
    /// Asked, because this paces requests: one that failed still spent the
    /// request, and one that never commits — a provider refusing every time —
    /// would otherwise read as permanently due and spin the loop.
    private var askedAt: [String: Date] = [:]
    private var screensAsleep = false

    /// Whether either CLI is working right now. Its own clock — see
    /// `AgentActivityMonitor`.
    let activity: AgentActivityMonitor
    /// Watches live readings for a limit turning over, so the rail's mark can
    /// celebrate one. Independent of the alert rules; see `ResetWatch`.
    private let resetWatch = ResetWatch()
    /// Time-series samples of reported quota percentages (#138). Memory-only by
    /// default so tests and previews never write the user's file; the app hands
    /// in `QuotaHistory.shared`.
    let quotaHistory: QuotaHistory
    /// Whether a limit is being spent where this Mac's logs cannot see, which
    /// takes the value estimate off it. The app's own; previews and tests
    /// pass none, so they neither read the real transcripts nor write the file.
    let elsewhere: ElsewhereWatch?

    /// - Parameters:
    ///   - services: how an account is asked. Nil is the real providers.
    ///   - cache: where readings are reconciled and banked.
    ///   - clock: the time the pass watchdog and the pacing are measured by.
    init(settings: AppSettings, alerts: UsageAlerts? = nil, activity: AgentActivityMonitor = AgentActivityMonitor(),
         quotaHistory: QuotaHistory? = nil, elsewhere: ElsewhereWatch? = nil,
         services: (any UsageServiceFactory)? = nil, cache: UsageCache = .shared,
         clock: @escaping () -> Date = Date.init) {
        self.settings = settings
        self.activity = activity
        self.quotaHistory = quotaHistory ?? QuotaHistory(file: nil)
        self.elsewhere = elsewhere
        networkProxy = settings.networkProxy
        usesRustCore = settings.usesRustCore
        routes = Self.routes(in: settings)
        enabled = Set(settings.shownAccounts)
        self.alerts = alerts
        self.services = services ?? LiveUsageServices(settings: settings, appServer: appServer)
        self.cache = cache
        balances = services == nil ? .shared : BalanceBaselines(file: nil)
        deepSeekBalances = services == nil ? .deepSeek : BalanceBaselines(file: nil)
        self.clock = clock

        for account in settings.allAccounts {
            usage[account.id] = Self.initialState(for: account)
        }
    }

    /// What an account shows before anything has been fetched for it.
    ///
    /// **Not always "loading".** A provider that needs a credential Pulse
    /// hasn't got never loads: nothing is queued for it. Seeded as `.loading`
    /// its settings pane read "Reading…" for ever.
    private static func initialState(for account: AccountKey) -> ProviderUsage {
        // `keepsOwnCredential`, not `usesAPIKey`: the question is whether Pulse
        // holds something for this provider, not whether the user pastes it
        // (Copilot's pane read "Reading…" for ever). A placeholder must not
        // probe keys: this store also holds slots for providers not chosen.
        guard account.isPrimary, account.provider.keepsOwnCredential
        else { return .unavailable(account, reason: .loading) }

        // And the remedy differs: a sign-in is not a key to paste.
        let reason: ProviderUsage.Unavailability = if account.provider == .copilot {
            .notSignedIn
        } else if account.provider.profile?.credential == .apiKey(optional: true)
                    || account.provider.profile?.asksItsApp == true {
            // The field is a second way in; the first is a login this Mac may
            // already have, or an app that may be running, which only a fetch
            // can find.
            .loading
        } else if account.provider.profile != nil, account.provider.readsBrowserStorage {
            .sessionMissing
        } else if account.provider.usesSessionCookie {
            .ollamaSessionMissing
        } else {
            .apiKeyMissing
        }
        return .unavailable(account, reason: reason)
    }

    /// How many limit reset credits Codex's first account has, for its card —
    /// nil while the switch is off or before the first answer. Asked beside
    /// every Codex refresh rather than inside it: it is a second call to a
    /// different route, and a slow app server must not hold the ring up.
    private(set) var codexResetCredits: CodexResetCredits?
    /// Which ask is the latest. Two can be in flight — a ring click right
    /// after a pass — and the one that answers last is not always the one
    /// asked last: an app server timing out after twenty seconds must not
    /// put "Not available" over the count a later ask already brought back.
    private var codexResetCreditsAsk = 0

    /// Settings can request this row without refreshing the quota.
    ///
    /// **Two reasons to ask**: the card's row (`CardPart.resetCredits`) and
    /// the expiry reminder (`AppSettings.alertsBeforeCreditExpiry`), each on
    /// its own. The answer goes to the card only while its row is on, so the
    /// reminder alone never puts a row on the card or the menu.
    func refreshCodexResetCredits() {
        codexResetCreditsAsk += 1
        let ask = codexResetCreditsAsk
        let codex = AccountKey(.codex)
        let shows = settings.cardParts(for: codex).contains(.resetCredits)
        if !shows || !settings.isEnabled(codex) { codexResetCredits = nil }
        guard settings.readsCodexResetCredits else { return }
        Task { [weak self] in
            guard let self, ask == self.codexResetCreditsAsk, self.settings.readsCodexResetCredits else { return }
            let reading = await self.services.codexResetCredits()
            guard ask == self.codexResetCreditsAsk, self.settings.readsCodexResetCredits else { return }
            if self.settings.cardParts(for: codex).contains(.resetCredits) {
                self.codexResetCredits = reading.summary
            }
            if self.settings.alertsBeforeCreditExpiry {
                self.alerts?.observeResetCredits(reading.expiring, for: codex, at: self.clock())
            }
        }
    }

    /// Codex's reset credits and account totals, which only its app server
    /// reports. Fetched when the settings pane asks rather than on the refresh
    /// loop: nothing on the rail shows them, and the call starts a process.
    func codexAccountUsage() async -> CodexAccountUsage? {
        guard settings.isEnabled(AccountKey(.codex)) else { return nil }
        return await services.codexAccountUsage()
    }

    /// A saved key affects one account. Launch and global changes reload the rail.
    func loadAPIKeys(for account: AccountKey? = nil) {
        if let account {
            reloadCredential(for: account)
        } else {
            for provider in Provider.builtIn { reloadCredential(for: AccountKey(provider)) }
        }
    }

    private func reloadCredential(for account: AccountKey) {
        guard account.isPrimary else { return }
        let provider = account.provider
        let enabled = settings.isEnabled(account)
        if provider == .openCodeGo || provider == .deepSeek {
            if enabled { services.prepareConsole(for: provider) }
            else { services.clearConsoleFlag(for: provider) }
        }
        guard provider.keepsOwnCredential else { return }
        apiKeys[provider] = enabled ? services.storedKey(for: provider) : nil

        // Entering or clearing a key changes what a provider *can* report, and
        // one that still has nothing to show should say which of the two it is
        // rather than going on claiming to be loading. Only a placeholder is
        // rewritten — a reading that has actually been taken is left alone.
        guard case .unavailable(let reason) = usage[account.id]?.state,
              [.loading, .apiKeyMissing, .ollamaSessionMissing, .sessionMissing, .localAppClosed,
               .apiKeyRefused, .signedOut, .notSignedIn].contains(reason)
        else { return }
        usage[account.id] = Self.initialState(for: account)
    }

    /// Whether a provider's CLI is working at this moment.
    func isRunning(_ provider: Provider) -> Bool { activity.running.contains(provider) }

    /// Whether this provider's CLI finished a turn just now.
    ///
    /// Six seconds: long enough for something on the rail to pick it up on
    /// the next frame, short enough that reopening the panel a minute later
    /// does not replay it. The robot in a ring nods on it (`RobotCue`).
    func justFinishedWorking(_ provider: Provider, within span: TimeInterval = 6,
                             now: Date = Date()) -> Bool {
        guard let at = activity.finishedAt[provider] else { return false }
        return now.timeIntervalSince(at) >= 0 && now.timeIntervalSince(at) <= span
    }

    /// Whether this account's limit turned over just now. See `ResetWatch`.
    func justReset(_ account: AccountKey, now: Date = Date()) -> Bool {
        resetWatch.justReset(account, now: now)
    }

    /// Whether this provider is being refreshed explicitly from its ring.
    /// Automatic background passes stay silent on the rail.
    func isRefreshing(_ account: AccountKey) -> Bool {
        isRefreshing && refreshingAccount == account
    }

    func start() {
        guard !settings.needsProviderSelection, observers.isEmpty else { return }
        NetworkPath.start()
        observe()
        loadAPIKeys()
        updateActivityMonitor()

        // Last time's numbers, on screen before the first request goes out.
        // They arrive marked stale, so the card says when they were taken and a
        // window that has since reset is dropped rather than aged; without
        // them every ring is blank for most of a second on a cold start.
        // **Restored before the first request goes out, not alongside it:** an
        // unavailable slot is not always empty, and a pass that already landed
        // `.apiKeyMissing` or `.signedOut` (a real answer) got yesterday's
        // percentages put over it by a cache entry arriving later.
        enabled = Set(settings.shownAccounts)
        Task { [accounts = settings.shownAccounts, revisions = loginRevisions] in
            for account in accounts {
                guard let cached = await self.cache.lastReading(for: account),
                      self.settings.isEnabled(account), self.loginRevisions[account] == revisions[account],
                      self.cacheClears[account] == nil else { continue }
                // Nothing has been fetched yet, so anything but the seeded
                // placeholder would be a reading — and there cannot be one.
                guard case .unavailable = self.usage(for: account).state else { continue }
                self.usage[account.id] = cached
            }

            self.refresh()
        }

        // Only relevant when the app server is being used as a fallback; it
        // pushes when limits change, which saves waiting for the next tick.
        Task { [appServer, self] in
            await appServer.setRateLimitsChangedHandler { [weak self] in
                Task { @MainActor in self?.refresh() }
            }
        }
    }

    /// The user hovered the rail to read a card, which is the clearest sign
    /// they want these numbers to be current.
    func noteLooked() {
        signals.lastLooked = clock()

        // A rail is crossed ring by ring, so this is called several times a
        // second. Asking once is the point; asking once per ring is a storm.
        let asked = lastLookRefresh.map { clock().timeIntervalSince($0) < Self.lookCooldown } ?? false

        // Reading a stale card is the moment a slow cadence is most obviously
        // wrong, so this asks straight away rather than tightening the loop
        // and waiting for it.
        //
        // **Or when the loop has plainly stopped.** The system can nap a
        // background app's timer, and a pass that never returned takes the
        // schedule with it; a reading far older than its cadence is the
        // evidence, and the pointer arriving is the cheapest place to act.
        if !asked, currentInterval > AdaptiveRefresh.floor || isOverdue {
            lastLookRefresh = clock()
            refresh()
        } else {
            scheduleNext()
        }
    }

    /// How long this provider may be left between asks.
    ///
    /// A fixed interval chosen in Settings applies to everything equally —
    /// somebody who picked five minutes meant five minutes. Only `.automatic`
    /// paces providers differently, and only ever to ask sooner.
    private func interval(for provider: Provider) -> TimeInterval {
        settings.refreshInterval.seconds
            ?? adaptiveInterval(watched: provider.spendingIsWatchedLocally)
    }

    private func adaptiveInterval(watched: Bool = true) -> Double {
        if RustMode.enabled, let interval = RustData.interval(signals, watched: watched, at: clock()) {
            return interval
        }
        return AdaptiveRefresh.interval(for: signals, isWatched: watched)
    }

    /// Whether the newest reading is older than the loop's own cadence allows.
    ///
    /// Twice the interval plus a minute: one missed tick is a slow network,
    /// two is a loop that has stopped.
    private var isOverdue: Bool {
        // **Never read is not overdue.** An unavailable reading carries no
        // `observedAt`, so a Mac where nothing is configured, or every enabled
        // provider is refusing, answered yes for ever, and sweeping the rail
        // sent one request per ring (measured: thirteen calls for twelve
        // rings). Every signal in this loop may only make it wait *longer*.
        guard let newest = usage.values.compactMap(\.observedAt).max() else { return false }
        return clock().timeIntervalSince(newest) > currentInterval * 2 + 60
    }

    /// Recompute the clock separately from changing the set of requests.
    func settingsChanged(_ change: AppSettings.UsageChange = .all) {
        if settings.usesRustCore != usesRustCore {
            usesRustCore = settings.usesRustCore
            // Disown the old batch before touching the credential cache.
            // A late completion cannot bank data or post a second alert.
            refreshTask?.cancel()
            generation += 1
            currentPass = generation
            isRefreshing = false
            refreshStartedAt = nil
            refreshingAccount = nil
            queued.removeAll()
            queuedSettings.removeAll()
            queuedTimer.removeAll()
            queuedFullPass = false
            codexResetCreditsAsk += 1
            if usesRustCore { Task { [appServer] in await appServer.shutDown() } }
        }
        if settings.needsProviderSelection {
            guard change == .selection, !enabled.isEmpty else { return }
            for account in enabled { disownRequests(for: account) }
            enabled.removeAll()
            apiKeys.removeAll()
            updateActivityMonitor()
            scheduleNext()
            return
        }
        if change == .schedule {
            updateActivityMonitor()
            scheduleNext()
            return
        }
        let proxyChanged = networkProxy != settings.networkProxy
        networkProxy = settings.networkProxy
        // Remember the transition even if this slot is back on by the time
        // the request returns. Switching off keeps the last good history.
        let shown = Set(settings.shownAccounts)
        let added = shown.subtracting(enabled)
        let removed = enabled.subtracting(shown)
        for account in removed {
            disownRequests(for: account)
        }
        enabled = shown
        let now = Self.routes(in: settings)
        var moved: Set<AccountKey> = []
        for (account, route) in now {
            if let old = routes[account], old != route {
                invalidateReading(for: account)
                moved.insert(account)
            }
        }
        routes = now
        if change == .selection || change == .all { updateActivityMonitor() }
        if !proxyChanged, change != .all {
            var targets = added.union(moved)
            if case .accounts(let edited) = change { targets.formUnion(edited) }
            targets.formIntersection(shown)
            // A route change can select another credential slot. No other
            // account's key or console history needs to be read for it.
            for account in moved.union(added).union(removed) { reloadCredential(for: account) }
            if targets.isEmpty { scheduleNext() }
            else { refresh(dueOnly: false, restrictingTo: targets) }
            return
        }
        loadAPIKeys()
        guard proxyChanged else { refresh(); return }

        // The process inherits its environment only when it starts. Tear down
        // one already running before the full pass is queued, so its next call
        // is made by a child carrying the new proxy.
        Task { [weak self, appServer] in
            await appServer.shutDown()
            self?.refresh()
        }
    }

    private static func routes(in settings: AppSettings) -> [AccountKey: Route] {
        var routes: [AccountKey: Route] = [:]
        for account in settings.allAccounts {
            let site: String? = switch account.provider {
            case .minimax: settings.minimaxSite.rawValue
            case .qoder: settings.qoderSite.rawValue
            case .stepFun: settings.stepFunSite.rawValue
            default: settings.profileSite(for: account.provider)?.id
            }
            routes[account] = Route(site: site, source: settings.source(for: account),
                                    address: settings.serverAddress(for: account))
        }
        return routes
    }

    /// Nothing shows the spinner while the panel is off screen or the display
    /// is asleep, so nothing needs watching either.
    /// Internal so tests can check selection without starting provider requests.
    func updateActivityMonitor() {
        if !settings.needsProviderSelection && settings.isPanelVisible && !screensAsleep {
            activity.start(providers: Set(settings.shownAccounts.map(\.provider)))
        } else {
            activity.stop()
        }
    }

    func stop() {
        timer?.invalidate()
        timer = nil
        activity.stop()
        observers.forEach { $0.center.removeObserver($0.token) }
        observers.removeAll()
        Task { [appServer] in await appServer.shutDown() }
    }

    /// - Parameter dueOnly: leave every provider alone whose own cadence has
    ///   not come round yet. True only from the timer; see `providersToAsk`.
    func refresh(dueOnly: Bool = false) {
        refresh(dueOnly: dueOnly, restrictingTo: nil)
    }

    private func refresh(dueOnly: Bool, restrictingTo targets: Set<AccountKey>?) {
        guard !settings.needsProviderSelection else { return }
        if isRefreshing, let started = refreshStartedAt,
           clock().timeIntervalSince(started) > Self.passCeiling {
            // Whatever it was waiting for is not coming. Letting the next pass
            // through is the only thing that can restart the loop — and the
            // abandoned one is disowned here rather than merely unblocked, or
            // it comes back later and overwrites whatever has happened since.
            isRefreshing = false
            generation += 1
        }

        guard !isRefreshing else {
            // `settingsChanged()` is the main caller: dropping this left a
            // provider switched on mid-pass on `.loading` until the next tick.
            if let targets { queuedSettings.formUnion(targets) }
            else if dueOnly { queuedTimer = enabled }
            else { queuedFullPass = true }
            return
        }
        isRefreshing = true
        refreshStartedAt = clock()
        refreshingAccount = nil
        generation += 1
        currentPass = generation
        invalidatedAccounts.removeAll()
        let pass = generation

        let previous = usage

        // Nothing is fetched for a provider that isn't on the rail: it would
        // spend someone else's request, and read a credential, for a figure
        // nobody is going to see.
        // **And only the ones that are due.** One timer still drives the loop,
        // but each provider has its own cadence under `.automatic`, so a pass
        // woken for DeepSeek must not drag sixteen other services along with
        // it. Everything not asked keeps the reading it already has: the
        // commit loop below is gated on this same set.
        let now = clock()
        let accounts = settings.shownAccounts.filter { targets?.contains($0) ?? true }
        let wanted = Self.providersToAsk(
            from: accounts,
            dueOnly: dueOnly,
            askedAt: askedAt,
            interval: { self.interval(for: $0) },
            now: now
        )
        for provider in wanted { askedAt[AccountKey(provider).id] = now }
        // Primary accounts are asked side by side in one group rather than
        // one after another: there are dozens of them, and nothing about one
        // depends on another. Built here, on the main actor, so what each
        // reads from settings and the key store is read at the start of the
        // pass.
        let asked = accounts.filter { $0.isPrimary && wanted.contains($0.provider) }
        let primaries = asked.map { fetch(for: $0, liveKey: false) }
        // Added accounts stay on the loop's own cadence: every one of them is
        // an agent whose transcripts this Mac can see, so the signals are not
        // blind to any of them.
        let extras = accounts
            .filter { !$0.isPrimary && $0.provider != .pulseExtension }
            .map { ($0, fetch(for: $0, liveKey: false)) }
        // Extensions are read side by side rather than in that queue: each is
        // a program with its own time limit, and one taking all of it must not
        // make every other extension wait behind it.
        let extensionAccounts = accounts.filter { settings.pulseExtension(for: $0) != nil }
        let extensions = extensionAccounts.map { fetch(for: $0, liveKey: false) }

        refreshTask = Task {
            let rawPrimaries = await Self.fetchTogether(primaries)

            // **The disowning is checked before anything is written.**
            // `reconciled` banks what it is given, so a given-up pass used to
            // put stale readings on disk, where the next launch reads them.
            guard pass == self.currentPass else { return }

            // **One collection for the rest of the pass.** A refusal (rate
            // limit, expired token, a dropped VPN) falls back to the last good
            // reading, marked stale. The commit loop and the change test read
            // the same rows, so a provider cannot be committed yet missing from
            // the comparison (Devin's moves once never shortened the interval).
            var results: [BatchResult] = []
            for (account, raw) in zip(asked, rawPrimaries) {
                guard pass == self.currentPass else { return }
                guard self.accepts(account) else { continue }
                let answer = await self.settle(raw)
                results.append(BatchResult(provider: account.provider, raw: answer.raw, fetched: answer.fetched))
            }

            // Accounts Pulse signed in to itself, read one at a time: each
            // may have to renew its token first, and they are few.
            //
            // Held rather than written as they arrive: this is the longest
            // part of a pass (a token renewal is a round trip), so the likeliest
            // to be disowned, and it once wrote into `usage` with no check.
            var fetchedExtras: [(String, ProviderUsage, ProviderUsage)] = []
            for (account, fetch) in extras {
                guard pass == self.currentPass else { return }
                guard self.accepts(account) else { continue }
                let raw = await Self.toItsEnd(fetch)
                guard pass == self.currentPass else { return }
                guard self.accepts(account) else { continue }
                let answer = await self.settle(raw)
                fetchedExtras.append((account.id, answer.fetched, answer.raw))
            }
            let extensionReadings = await Self.fetchTogether(extensions)
            guard pass == self.currentPass else { return }
            for (account, reading) in zip(extensionAccounts, extensionReadings) {
                guard pass == self.currentPass else { return }
                guard self.accepts(account) else { continue }
                let answer = await self.settle(reading)
                fetchedExtras.append((account.id, answer.fetched, answer.raw))
            }

            // **A disowned pass writes nothing.** It was given up on, another
            // has run since, and everything below would put its stale readings
            // over newer ones and clear flags that now belong elsewhere.
            guard pass == self.currentPass else { return }

            results.removeAll { !self.accepts(AccountKey($0.provider)) }
            for (id, usage, raw) in fetchedExtras { self.commit(usage, raw: raw, for: id) }

            // Only what was actually fetched is written back. A provider that
            // is off the rail was never asked, so its slot here would be
            // overwritten with a stale cache entry every automatic pass —
            // quietly undoing the deliberate refresh its own settings pane
            // offers, a minute or two after the user pressed it.
            for result in results {
                self.commit(result.fetched, raw: result.raw, for: AccountKey(result.provider).id)
            }
            self.isRefreshing = false
            self.refreshStartedAt = nil
            self.refreshingAccount = nil
            self.settleCore()

            // Compare the windows only. `observedAt` moves on every successful
            // fetch, so including it would report a change every single time
            // and the loop would never slow down. `results` holds only the
            // providers that were actually asked, so a switched-off one — whose
            // slot was never written — cannot compare as "moved" on every pass
            // and pin the adaptive interval at its floor.
            if Self.didAnythingMove(results, previous: previous) {
                self.signals.lastChange = self.clock()
            }

            if wanted.contains(.codex), self.accepts(AccountKey(.codex)) { self.refreshCodexResetCredits() }
            self.scheduleNext()
            self.runQueued(covering: accounts)
        }
    }

    private func accepts(_ account: AccountKey) -> Bool {
        enabled.contains(account) && settings.isEnabled(account) && !invalidatedAccounts.contains(account)
    }

    private func canStart(_ account: AccountKey, pass: Int) -> Bool {
        pass == currentPass && accepts(account)
    }

    private func disownRequests(for account: AccountKey) {
        invalidatedAccounts.insert(account)
        queued.remove(account)
        queuedSettings.remove(account)
        if account.isPrimary { starterReadings[account.provider] = nil }
        if account == AccountKey(.codex) {
            codexResetCreditsAsk += 1
            codexResetCredits = nil
        }
    }

    private func forgetObservations(for account: AccountKey) {
        quotaHistory.forget(account)
        resetWatch.forget(account)
        alerts?.forget(account)
        elsewhere?.forget(account)
        baselines(for: account).forget(account)
    }

    private func invalidateReading(for account: AccountKey) {
        disownRequests(for: account)
        usage[account.id] = .unavailable(account, reason: .loading)
        diagnostics[account.id] = nil
        keyQuotas[account] = nil
        forgetObservations(for: account)
        loginRevisions[account, default: 0] += 1
        // A ring click or a second settings change can race this disk work.
        // Every replacement request waits for its slot's outstanding clears.
        let revision = loginRevision(for: account)
        cacheClears[account] = Task { [weak self, cache, previous = cacheClears[account]] in
            await previous?.value
            await cache.forget(account)
            guard self?.loginRevision(for: account) == revision else { return }
            self?.cacheClears[account] = nil
        }
    }

    /// Clears any banked reading for `account` before refreshing it, used when
    /// switching or signing out of a credential source so an older account's
    /// figures cannot stand in while the new login is fetched.
    func resetReading(for account: AccountKey) {
        invalidateReading(for: account)
        refresh(account)
    }

    /// A new console always retires pending history reads. If the key owns
    /// the displayed quota, keep its observations until a new console actually
    /// supplies quota. A pinned console or an unknown login gets a full reset.
    func consoleSessionChanged(for account: AccountKey) {
        let source = settings.source(for: account)
        guard cacheClears[account] == nil,
              source == .apiKey || (source == .automatic && keyQuotas[account] != nil)
        else {
            resetReading(for: account)
            return
        }
        disownRequests(for: account)
        loginRevisions[account, default: 0] += 1
        keyQuotas[account] = .consoleReplaced
        refresh(account)
    }

    /// Drops everything shown and kept for an account that has been removed,
    /// so `--json` and the next launch do not carry a reading for a ring that
    /// no longer exists. Its slot is never reused, so this is tidying rather
    /// than a guard against one account's figures standing in for another's.
    func forgetRemoved(_ account: AccountKey) {
        invalidateReading(for: account)
        usage[account.id] = nil
    }

    /// Re-fetches only the provider whose ring the user clicked.
    ///
    /// The automatic pass intentionally remains all-or-nothing so its two
    /// independent requests stay aligned on one clock. A manual refresh is
    /// narrower: it should not start the other provider's helper or spend a
    /// second endpoint request when the user asked about one ring.
    func refresh(_ account: AccountKey) {
        // Provider panes stay reachable while their rail slot is switched
        // off. Their controls must not turn that into an unadvertised fetch.
        guard !settings.needsProviderSelection, settings.isEnabled(account) else { return }
        // Asked for by hand: the keychain may be asked again for Cursor's
        // sealed login, which an automatic pass does not do after a refusal.
        if account.provider == .cursor || account.provider == .grokBot { CursorKeychain.allowAsking() }
        // The same ceiling as the full pass, and for the same reason: this
        // path sets the flag too, so a ring click that never came back would
        // block every refresh after it.
        if isRefreshing, let started = refreshStartedAt,
           clock().timeIntervalSince(started) > Self.passCeiling {
            isRefreshing = false
        }

        guard !isRefreshing else {
            queued.insert(account)
            return
        }
        isRefreshing = true
        refreshStartedAt = clock()
        refreshingAccount = account
        // A timer that comes due during a ring click should still ask the
        // other primaries, even on the first refresh after launch.
        if account.isPrimary { askedAt[account.id] = refreshStartedAt }
        generation += 1
        currentPass = generation
        invalidatedAccounts.removeAll()
        let pass = generation

        let previous = usage[account.id]
        let startedAt = ContinuousClock.now
        let fetch = fetch(for: account, liveKey: true)

        refreshTask = Task {
            let raw = await Self.toItsEnd(fetch)

            guard pass == self.currentPass else { return }

            if self.accepts(account) {
                let answer = await self.settle(raw)
                guard pass == self.currentPass else { return }
                if self.accepts(account) {
                    self.commit(answer.fetched, raw: answer.raw, for: account.id)
                    if previous?.windows != answer.fetched.windows {
                        self.signals.lastChange = self.clock()
                    }
                }
            }

            // A local/status-line read can finish within one frame. Keep the
            // explicit feedback around long enough to be perceived; network
            // requests naturally exceed this and pay no extra delay.
            let minimumFeedback = Duration.milliseconds(650)
            let elapsed = startedAt.duration(to: .now)
            if elapsed < minimumFeedback {
                try? await Task.sleep(for: minimumFeedback - elapsed)
            }

            guard pass == self.currentPass else { return }
            self.isRefreshing = false
            self.refreshStartedAt = nil
            self.refreshingAccount = nil
            if account == AccountKey(.codex), self.accepts(account) { self.refreshCodexResetCredits() }
            self.scheduleNext()
            self.runQueued(covering: [account])
        }
    }

    /// **The one path from an account to its request.** Both passes build
    /// theirs here, so which service answers for which account, and with what
    /// credential, is decided once — by `services`.
    ///
    /// - Parameter liveKey: read the credential from the key store when the
    ///   launch-time cache has none. For a ring click: a provider's own pane
    ///   in Settings is reachable while it is switched off, so its key will
    ///   not be in the cache. A full pass only ever asks enabled accounts,
    ///   whose keys are.
    private func fetch(for account: AccountKey, liveKey: Bool) -> UsageFetch {
        let provider = account.provider
        let key: String?
        if !account.isPrimary {
            key = nil
        } else if liveKey {
            key = provider.keepsOwnCredential ? (apiKeys[provider] ?? services.storedKey(for: provider)) : nil
        } else {
            key = apiKeys[provider]
        }
        // Every request the check makes is recorded for the diagnostics.
        let fetch = services.fetch(for: account, key: key)
        return { [weak self, pass = currentPass, clear = cacheClears[account]] in
            await clear?.value
            guard await self?.canStart(account, pass: pass) == true else {
                // Preserve the batch's positional pairing. The same check at
                // reconciliation discards this placeholder without banking it.
                return .unavailable(account, reason: .loading)
            }
            return await ResponseLog.capture(fetch)
        }
    }

    /// This start of the Rust core was a good one (`CoreStarts`). Not said at
    /// once: the transcripts and the cards are read after the first pass.
    private func settleCore() {
        guard usesRustCore, coreSettling == nil else { return }
        coreSettling = Task { [weak self] in
            try? await Task.sleep(for: CoreStarts.settling)
            self?.settings.coreSettled()
            self?.coreSettling = nil
        }
    }

    /// Runs one request to its end even when the pass is given up on.
    /// Switching cores cancels the pass, and a cancelled request can throw away
    /// a login the service had already replaced (`OAuthLogin.refresh`).
    private nonisolated static func toItsEnd(_ fetch: @escaping UsageFetch) async -> ProviderUsage {
        await Task { await fetch() }.value
    }

    /// Asks every account at once and returns the answers in the order given.
    private nonisolated static func fetchTogether(_ fetches: [UsageFetch]) async -> [ProviderUsage] {
        await withTaskGroup(of: (Int, ProviderUsage).self) { group in
            for (index, fetch) in fetches.enumerated() {
                group.addTask { (index, await toItsEnd(fetch)) }
            }
            var readings = [ProviderUsage?](repeating: nil, count: fetches.count)
            for await (index, reading) in group { readings[index] = reading }
            return readings.compactMap { $0 }
        }
    }

    /// What an answer becomes before it is shown: its balance ring, then the
    /// cache's say. Returns both, because the alert rules and the diagnostics
    /// want the raw answer as well as the reconciled one.
    private func settle(_ raw: ProviderUsage) async -> (raw: ProviderUsage, fetched: ProviderUsage) {
        let account = raw.account
        if raw.state == .live, raw.reportsSomething, account.provider == .deepSeek || account.provider == .openCodeGo {
            if raw.origin == .webSession {
                if keyQuotas.removeValue(forKey: account) == .consoleReplaced {
                    forgetObservations(for: account)
                }
            } else if keyQuotas[account] == nil {
                // Further key replies leave a console replacement pending.
                keyQuotas[account] = .confirmed
            }
        }
        let answered = ringed(Self.namingHeldBack(raw, isHoldingBack: NetworkSession.isHoldingBack))
        return (answered, await cache.reconciled(answered))
    }

    /// A request "System Proxy Only" refused fails like a dropped connection,
    /// and a service reports that as unreachable. While the guard is refusing,
    /// that is what happened, so the reading says so — a route that did not
    /// need the network (a helper, a local file) answers as it would anyway.
    nonisolated static func namingHeldBack(_ raw: ProviderUsage, isHoldingBack: Bool) -> ProviderUsage {
        guard isHoldingBack, raw.state == .unavailable(.unreachable) else { return raw }
        var named = ProviderUsage.unavailable(raw.account, reason: .systemProxyOff)
        named.attempts = raw.attempts
        named.responses = raw.responses
        named.origin = raw.origin
        named.sourceScope = raw.sourceScope
        return named
    }

    private func baselines(for account: AccountKey) -> BalanceBaselines {
        account == AccountKey(.deepSeek) ? deepSeekBalances : balances
    }

    /// An API account's balance with the ring its basis gives it.
    private func ringed(_ raw: ProviderUsage) -> ProviderUsage {
        let account = raw.account
        // Extensions too: one that reports a balance and no limit is a relay's
        // prepaid credit, and `applying` leaves every other reading as it is.
        // And Xiaomi's pay-as-you-go account, which has a balance and no plan
        // (#82); a Coding Plan reading has its window and is left as it came.
        let takesRing = account.provider == .pulseExtension || account.provider == .xiaomiMiMo
            || account.provider.billing == .api
        guard takesRing else { return raw }
        return BalanceRing.applying(
            basis: settings.balanceBasis(for: account),
            budget: settings.balanceBudget(for: account),
            to: raw, baselines: baselines(for: account)
        )
    }

    private func runQueued(covering accounts: [AccountKey]) {
        // A whole pass supersedes the individual ones it would have covered.
        if queuedFullPass {
            queuedFullPass = false
            queuedTimer.removeAll()
            queued.removeAll()
            queuedSettings.removeAll()
            refresh()
            return
        }

        if !queuedTimer.isEmpty { queuedTimer.subtract(accounts.lazy.filter { !$0.isPrimary }) }
        while let account = queued.popFirst() {
            guard settings.isEnabled(account) else { continue }
            queuedSettings.remove(account)
            refresh(account)
            return
        }
        let edited = queuedSettings.intersection(enabled)
        queuedSettings.removeAll()
        if !edited.isEmpty {
            refresh(dueOnly: false, restrictingTo: edited)
            return
        }
        if !queuedTimer.isEmpty {
            let remaining = queuedTimer.intersection(enabled)
            queuedTimer.removeAll()
            if !remaining.isEmpty { refresh(dueOnly: true, restrictingTo: remaining) }
        }
    }

    /// Writes a fetched reading into the table, and lets the alerts see it.
    ///
    /// **Every fetched reading goes through here, and only fetched ones.** The
    /// seeded placeholders and the cache restored at launch are written
    /// directly: neither is something Pulse has just observed, and running the
    /// restored cache through the alert rules would announce a fortnight of
    /// crossings the moment the app opened.
    private func commit(_ fetched: ProviderUsage, raw: ProviderUsage, for id: String) {
        // The replies belong to the diagnostics, not to the table every view
        // of the panel reads.
        guard let account = AccountKey(id: id), accepts(account) else { return }
        if let identity = raw.pendingClaudeIdentity {
            ClaudeAccountIdentity.remember(identity, for: account)
        }
        var fetched = fetched
        fetched.pendingClaudeIdentity = nil
        fetched.responses = []
        usage[id] = fetched
        diagnostics[id] = ConnectionDiagnostic(
            raw: raw.recordingSoleRoute(), displayed: fetched,
            previous: diagnostics[id], now: clock()
        )
        if account.isPrimary, WindowPrimer.providers.contains(account.provider) {
            starterReadings[account.provider] = LiveWindows(raw, at: clock())
        }
        // Before the alert rules, and regardless of whether they are on: the
        // mark's celebration is not a notification.
        resetWatch.observe(fetched, as: account, now: clock())
        quotaHistory.observe(fetched, as: account, now: clock())
        elsewhere?.observe(fetched, as: account, now: clock())
        guard let alerts else { return }
        // Both: the panel shows the reconciled reading, and the alert rules
        // need the answer the service actually gave — `reconciled` swaps a
        // failure for cached figures, which loses the reason with it.
        alerts.observe(fetched, raw: raw, as: account)
    }

    /// Runs the alert rules over the readings already in hand.
    ///
    /// Turning the threshold on — or lowering it — is a moment where a limit
    /// can already be over the line, and the documented behaviour is that such
    /// a limit is announced *once, immediately*. Without this it waited for the
    /// next pass, which on the adaptive interval is up to half an hour: the
    /// setting looked broken to anyone who switched it on to check.
    ///
    /// Only `.live` readings, and each is its own raw fetch — a cached or
    /// unavailable one has nothing to witness and must not be dressed up as a
    /// successful pass.
    func reconsiderAlerts() {
        guard let alerts else { return }
        let now = clock()
        var needsRefresh = false
        for account in settings.shownAccounts {
            let reading = usage(for: account)
            guard case .live = reading.state,
                  let observedAt = reading.observedAt,
                  now.timeIntervalSince(observedAt) <= UsageCache.maximumAge else {
                needsRefresh = true
                continue
            }
            if reading.current(at: now)?.windows.count != reading.windows.count {
                needsRefresh = true
            }
            alerts.observe(reading, raw: reading, as: account)
        }
        if needsRefresh { refresh() }
    }

    /// Whether this window's current cycle has been seen spent off this Mac.
    func usedElsewhere(_ window: UsageWindow, account: AccountKey) -> Bool {
        elsewhere?.usedElsewhere(window, account: account) ?? false
    }

    /// The last raw live fetch for the starter's first account. Launch cache never enters this table.
    func rawLiveWindows(for provider: Provider) -> LiveWindows? {
        starterReadings[provider]
    }

    func usage(for account: AccountKey) -> ProviderUsage {
        usage[account.id] ?? .unavailable(account, reason: .loading)
    }

    private func scheduleNext() {
        timer?.invalidate()
        guard !settings.needsProviderSelection else { return }

        signals.isPanelVisible = settings.isPanelVisible
        signals.isConstrained = screensAsleep
            || ProcessInfo.processInfo.isLowPowerModeEnabled
            || [.serious, .critical].contains(ProcessInfo.processInfo.thermalState)
        // The monitor is already watching the transcripts on its own clock, so
        // the refresh loop reads its answer rather than scanning again.
        signals.lastAgentActivity = activity.lastWrite

        // The soonest anything is due, so the provider on the shortest cadence
        // sets the alarm and the rest are simply not asked when it goes off.
        let now = clock()
        let waits = settings.shownAccounts.filter(\.isPrimary).map { account -> TimeInterval in
            let due = interval(for: account.provider)
            guard let asked = askedAt[account.id] else { return 0 }
            return max(due - now.timeIntervalSince(asked), 0)
        }
        // A floor on the *timer* rather than on any provider's cadence: with
        // nothing enabled, or with something perpetually due, this is what
        // stops the loop spinning.
        let adaptive = adaptiveInterval()
        let wait = RustMode.enabled
            ? PulseRust.timerWait(waits: waits, fixed: settings.refreshInterval.seconds, fallback: adaptive)
            : Self.timerWait(primaryWaits: waits, fixed: settings.refreshInterval.seconds, adaptive: adaptive)

        // **`currentInterval` is the cadence, not the countdown.** Settings
        // renders it as "Now: X minutes" and `isOverdue` multiplies it; as the
        // wait until the next tick it read "Now: 0 minutes" and collapsed the
        // half-hour providers' overdue threshold to about eleven minutes.
        currentInterval = settings.refreshInterval.seconds
            ?? adaptiveInterval()

        let timer = Timer.scheduledTimer(withTimeInterval: wait, repeats: false) { [weak self] _ in
            // **The one caller that honours each provider's own cadence.**
            MainActor.assumeIsolated { self?.refresh(dueOnly: true) }
        }
        // `.common` so the loop keeps running while a menu or a drag has the
        // run loop in another mode.
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    /// The things that change how often it is worth asking, none of which
    /// arrive on their own schedule.
    private func observe() {
        let workspace = NSWorkspace.shared.notificationCenter

        observers = [
            observe(NSWorkspace.screensDidSleepNotification, on: workspace) { store in
                store.screensAsleep = true
                store.updateActivityMonitor()
            },
            observe(NSWorkspace.screensDidWakeNotification, on: workspace) { store in
                store.screensAsleep = false
                store.updateActivityMonitor()
                // Whatever happened while the display was off, the numbers on
                // screen are now the oldest they will ever be.
                store.refresh()
            },
            // The *system* waking, which is a different notification from the
            // screen waking and does not always come with it — a Mac woken
            // with its lid shut, on an external display, gets one and not the
            // other. A timer's fire date passed while asleep is exactly the
            // case that needs asking again.
            observe(NSWorkspace.didWakeNotification, on: workspace) { store in
                store.refresh()
            },
            // A route back after none (#134). The wake above usually comes
            // before Wi-Fi has rejoined, so its pass reads nothing new, and
            // the timer's next one can be half an hour off.
            observe(NetworkPath.returned) { store in
                store.refresh()
            },
            observe(ProcessInfo.thermalStateDidChangeNotification) { $0.scheduleNext() },
            observe(.NSProcessInfoPowerStateDidChange) { $0.scheduleNext() }
        ]
    }

    private func observe(
        _ name: Notification.Name,
        on center: NotificationCenter = .default,
        handler: @escaping @MainActor (UsageStore) -> Void
    ) -> (center: NotificationCenter, token: any NSObjectProtocol) {
        let token = center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                handler(self)
            }
        }
        return (center, token)
    }
}
