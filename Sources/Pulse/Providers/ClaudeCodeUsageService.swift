// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The main route is the account's usage endpoint, reached with the OAuth
/// credentials Claude Code stored in the login keychain. It answers with every
/// limit at once (5-hour, weekly, per-model weekly) whenever asked.
///
/// Without a usable token it falls back to what `StatusLineHook` last
/// captured. That route is documented and needs no credentials, but it is a
/// push: figures arrive only after a response, so between sessions the reading
/// ages, hence `.stale`.
///
/// The endpoint is what Claude Code itself calls, not public API, so it can
/// change without notice; that is the other reason the status line route stays.
struct ClaudeCodeUsageService: Sendable {
    var keychainService = "Claude Code-credentials"

    var credentialsFile: URL = URL(fileURLWithPath: ProviderInputs.current.home())
        .appending(path: ".claude/.credentials.json")

    var endpoint = URL(string: "https://api.anthropic.com/api/oauth/usage")!

    var cacheFile: URL = StatusLineHook.cacheFile

    /// Past this, a status line reading is labelled old: a session refreshes it
    /// after every response.
    var freshFor: TimeInterval = 10 * 60

    /// An account Pulse signed in to itself. No route to choose: the status
    /// line and stored CLI login belong to the CLI's account, not this one.
    func fetch(account: AccountKey, token: String) async -> ProviderUsage {
        await endpointUsage(account: account, token: token).recording(.endpoint)
    }

    private func endpointUsage(account: AccountKey, token: String) async -> ProviderUsage {
        switch await fetchOverHTTP(token: token, for: account) {
        case .success(let usage): return usage
        case .needsFreshCredentials: return .unavailable(account, reason: .claudeLoginExpired)
        case .failed(let reason): return .unavailable(account, reason: reason)
        }
    }

    func fetch(source: UsageSource = .automatic) async -> ProviderUsage {
        switch source {
        case .tooling:
            // Pinned: a missing reading is reported, not answered from elsewhere.
            // The endpoint is never tried, so calling a stored token expired
            // would be a guess.
            return (readCapturedUsage()
                ?? .unavailable(.claudeCode, reason: StatusLineHook.isInstalled ? .awaitingResponse : .notConnected))
                .recording(.statusLine)

        case .desktopApp:
            // Pinned: a failure is reported. Reached explicitly, so a keychain
            // prompt is allowed.
            return await ClaudeDesktopSession.usage(for: AccountKey(.claudeCode)).recording(.desktopSession)

        case .endpoint:
            guard let token = await loadAccessToken() else {
                return ProviderUsage.unavailable(.claudeCode, reason: .claudeSignInRequired).recording(.endpoint)
            }
            return await endpointUsage(account: AccountKey(.claudeCode), token: token).recording(.endpoint)

        case .automatic, .apiKey, .browserSession, .savedLogin, .pulseSignIn:
            // Read once: both answers come from one blob (an expired token is
            // still evidence of a login) and each read spawns `security`.
            let credentials = await storedCredentials()
            let hadCredentials = credentials != nil
            var attempts: [ConnectionDiagnostic.Attempt] = []
            if let token = credentials.flatMap(Self.unexpiredAccessToken) {
                switch await fetchOverHTTP(token: token, for: AccountKey(.claudeCode)) {
                case .success(let usage):
                    return usage.recording(.endpoint)
                case .needsFreshCredentials:
                    attempts.append(.init(route: .endpoint, state: .unavailable(.claudeLoginExpired)))
                    break // fall through to the desktop session, then the status line
                case .failed(let reason):
                    // A network stumble should not hide a good captured reading.
                    var failure = ProviderUsage.unavailable(.claudeCode, reason: reason).recording(.endpoint)
                    if let capture = readCapturedUsage() {
                        return capture.recording(.statusLine, after: failure.attempts)
                    }
                    failure.attempts.append(.init(route: .statusLine, state: .unavailable(
                        StatusLineHook.isInstalled ? .awaitingResponse : .notConnected
                    )))
                    return failure
                }
            } else {
                attempts.append(.init(route: .endpoint, state: .unavailable(
                    hadCredentials ? .claudeLoginExpired : .claudeSignInRequired
                )))
            }

            // **Before the status line.** That route is a push that only moves
            // while a session runs, and a Mac driven through the desktop app
            // never renders a status line, so the panel sat on yesterday's
            // figures with a refresh button that did nothing. Live outranks
            // captured. Silent only; see `attemptIfAlreadyPermitted`.
            if let desktop = await ClaudeDesktopSession.attemptIfAlreadyPermitted(
                for: AccountKey(.claudeCode)
            ) {
                if desktop.compatible, case .live = desktop.usage.state {
                    return desktop.usage.recording(.desktopSession, after: attempts)
                }
                attempts.append(.init(route: .desktopSession, state: desktop.usage.state,
                                      discardedForAccountMismatch: !desktop.compatible))
            }

            if let capture = readCapturedUsage() { return capture.recording(.statusLine, after: attempts) }
            var failure = ProviderUsage.unavailable(.claudeCode, reason: capturedUsageProblem(hadCredentials: hadCredentials))
            failure.attempts = attempts + [.init(route: .statusLine, state: .unavailable(
                StatusLineHook.isInstalled ? .awaitingResponse : .notConnected
            ))]
            return failure
        }
    }

    private enum HTTPOutcome {
        case success(ProviderUsage)
        case needsFreshCredentials
        case failed(ProviderUsage.Unavailability)
    }

    private func fetchOverHTTP(token: String, for account: AccountKey) async -> HTTPOutcome {
        let login = await ProviderInputs.current.claudePlan.login(for: account, token: token)
        var request = URLRequest(url: endpoint)
        request.timeoutInterval = 20
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("oauth-2025-04-20", forHTTPHeaderField: "anthropic-beta")
        request.setValue("claude-cli (external, cli)", forHTTPHeaderField: "User-Agent")
        request.setValue("application/json", forHTTPHeaderField: "Accept")

        for attempt in 0...Self.retryLimit {
            do {
                let (data, response) = try await NetworkSession.shared.recordedData(for: request)
                guard let http = response as? HTTPURLResponse else { return .failed(.unreachable) }

                switch http.statusCode {
                case 200:
                    guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                        return .failed(.unreadableReply)
                    }
                    // **No waiting for the plan.** Awaiting the profile call held
                    // the already-parsed usage reading for 3.2s against a slow
                    // reply, at every launch and every six hours per account.
                    // The plan comes from the cache; a miss fills in next pass.
                    let plan = await ProviderInputs.current.claudePlan.plan(for: account, login: login, token: token)
                    return .success(Self.parse(root, for: account, plan: plan))
                case 401, 403:
                    return .needsFreshCredentials
                case 429:
                    return .failed(.rateLimited)
                default:
                    return .failed(.serverError)
                }
            } catch {
                guard attempt < Self.retryLimit, Self.isWorthRetrying(error) else {
                    return .failed(.unreachable)
                }
                try? await Task.sleep(for: .milliseconds(600 * (attempt + 1)))
            }
        }

        return .failed(.unreachable)
    }

    private static let retryLimit = 2

    /// A proxy or VPN dropping a connection shows up as `-1005`, which retrying
    /// usually clears (as in `CodexUsageService`).
    private static func isWorthRetrying(_ error: Error) -> Bool {
        guard let urlError = error as? URLError else { return false }
        return [
            .networkConnectionLost, .timedOut, .cannotConnectToHost,
            .cannotFindHost, .dnsLookupFailed
        ].contains(urlError.code)
    }

    private func loadAccessToken() async -> String? {
        await storedCredentials().flatMap(Self.unexpiredAccessToken)
    }

    /// Apart from `loadAccessToken`: "usable token" and "signed in at all"
    /// differ, and only this tells an expired login from no login.
    private func storedCredentials() async -> [String: Any]? {
        if let kept = await readKeychainCredentials() { return kept }
        return readCredentialsFile()
    }

    /// Shelling out to `security` keeps this to the CLI's own access. The first
    /// read can raise a permission prompt, and **a prompt nobody answers must
    /// not hold the pass**: the read runs through `BoundedProcess` and ends at
    /// `keychainDeadline`, long enough to click, short of `UsageStore`'s
    /// watchdog. A refused or unanswered prompt degrades to the credentials
    /// file, then the status line.
    private func readKeychainCredentials() async -> [String: Any]? {
        if let processes = ProviderInputs.current.processes {
            guard processes.find("security") != nil else { return nil }
        } else if Self.keychainPaused() { return nil }
        let result = await BoundedProcess.run(
            URL(fileURLWithPath: "/usr/bin/security"),
            ["find-generic-password", "-s", keychainService, "-w"],
            environment: nil,
            deadline: Self.keychainDeadline,
            outputCeiling: 1 << 20
        )
        if case .failure(.timedOut) = result, ProviderInputs.current.processes == nil { Self.pauseKeychain() }
        guard case .success(let data) = result else { return nil }
        return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    }

    static let keychainDeadline: TimeInterval = 60
    /// After a timed-out read, so an unanswered prompt is not re-raised every pass.
    static let keychainPause: TimeInterval = 30 * 60

    private static let keychainLock = NSLock()
    nonisolated(unsafe) private static var keychainPausedUntil: Date?

    private static func keychainPaused(now: Date = ProviderInputs.current.now()) -> Bool {
        keychainLock.withLock { keychainPausedUntil.map { now < $0 } ?? false }
    }

    private static func pauseKeychain(now: Date = ProviderInputs.current.now()) {
        keychainLock.withLock { keychainPausedUntil = now.addingTimeInterval(keychainPause) }
    }

    private func readCredentialsFile() -> [String: Any]? {
        guard let data = try? Data(contentsOf: credentialsFile) else { return nil }
        return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    }

    private static func unexpiredAccessToken(_ credentials: [String: Any]) -> String? {
        guard
            let oauth = credentials["claudeAiOauth"] as? [String: Any],
            let token = oauth["accessToken"] as? String
        else { return nil }

        // Expiry is in milliseconds. Nothing renews the token, so an expired
        // one counts as absent rather than costing a 401.
        if let expiresAt = number(oauth["expiresAt"]),
           Date(timeIntervalSince1970: expiresAt / 1000) <= ProviderInputs.current.now() {
            return nil
        }

        return token
    }

    /// The plan's name, which the usage reply does not carry. **A second
    /// request**, `GET /api/oauth/profile`, asked rarely since a subscription
    /// changes far less often than the refresh loop runs. The CLI account's
    /// reply also supplies the identity used for desktop fallback.
    actor ClaudePlan {
        static let shared = ClaudePlan()

        /// A token change refreshes the profile sooner than this limit.
        private static let freshFor: TimeInterval = 6 * 3600

        private struct Entry {
            let id = UUID()
            let tokenTag: Int
            var name: String?
            var checked: Date?
            var asking = false
        }
        private var entries: [AccountKey: Entry] = [:]

        func snapshot(for account: AccountKey) -> (name: String?, checked: Date)? {
            guard let entry = entries[account], let checked = entry.checked else { return nil }
            return (entry.name, checked)
        }

        /// Capture before the usage request. A later login in the same slot
        /// supersedes both the usage request's profile lookup and its result.
        func login(for account: AccountKey, token: String) -> UUID {
            let tag = token.hashValue
            if let entry = entries[account], entry.tokenTag == tag { return entry.id }
            let entry = Entry(tokenTag: tag)
            entries[account] = entry
            return entry.id
        }

        func plan(for account: AccountKey, login: UUID, token: String) async -> String? {
            guard let entry = entries[account], entry.id == login, entry.tokenTag == token.hashValue else { return nil }
            if entry.asking || entry.checked.map({ ProviderInputs.current.now().timeIntervalSince($0) < Self.freshFor }) == true {
                return entry.name
            }
            entries[account]?.asking = true
            let update = Task {
                guard entries[account]?.id == login else { return }
                let profile = await fetch(token: token)
                guard entries[account]?.id == login else { return }
                entries[account]?.name = profile?.name
                entries[account]?.checked = ProviderInputs.current.now()
                entries[account]?.asking = false
                if let profile, ProviderInputs.current.processes == nil {
                    ClaudeAccountIdentity.remember(profile.identity, for: account)
                }
            }
            if ProviderInputs.current.processes != nil { await update.value }
            return entry.name
        }

        private func fetch(token: String) async -> (name: String?, identity: ClaudeAccountIdentity.Fingerprint)? {
            var request = URLRequest(url: URL(string: "https://api.anthropic.com/api/oauth/profile")!)
            request.timeoutInterval = 15
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
            request.setValue("oauth-2025-04-20", forHTTPHeaderField: "anthropic-beta")
            request.setValue("claude-cli (external, cli)", forHTTPHeaderField: "User-Agent")
            request.setValue("application/json", forHTTPHeaderField: "Accept")

            guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request),
                  (response as? HTTPURLResponse)?.statusCode == 200,
                  let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
            else { return nil }

            return (planName(from: root), ClaudeAccountIdentity.fingerprint(fromProfile: root))
        }

        /// `subscription_type` first where present; otherwise `rate_limit_tier`,
        /// which holds the multiplier (Max 5× vs 20× are different products).
        /// Unfamiliar names are passed through tidied.
        nonisolated func planName(from root: [String: Any]) -> String? {
            let organization = root["organization"] as? [String: Any]

            let tier = (organization?["rate_limit_tier"] as? String)?.lowercased()
            // The multiplier lives only on the tier; keep it whichever name wins.
            let multiplier = tier.flatMap { t in ["20x", "5x"].first { t.hasSuffix("_" + $0) } }

            if let stated = (organization?["subscription_type"] as? String)
                ?? (root["subscription_type"] as? String) {
                let name = tidy(stated)
                return multiplier.map { "\(name) \($0)" } ?? name
            }

            guard let tier else {
                return (organization?["organization_type"] as? String).map(tidy)
            }
            let base: String = if tier.contains("max") {
                "Max"
            } else if tier.contains("team") {
                "Team"
            } else if tier.contains("enterprise") {
                "Enterprise"
            } else if tier.contains("pro") {
                "Pro"
            } else if tier.contains("free") {
                "Free"
            } else {
                tidy(tier)
            }
            return multiplier.map { "\(base) \($0)" } ?? base
        }

        nonisolated private func tidy(_ raw: String) -> String {
            raw.split(whereSeparator: { $0 == "_" || $0 == "-" })
                .map { $0.prefix(1).uppercased() + $0.dropFirst() }
                .joined(separator: " ")
        }
    }

    /// Internal because the desktop route answers with the same shape
    /// (`limits[]` with `kind`/`percent`/`severity`/`resets_at`/`scope`, the
    /// older top-level pair behind it); two readers could disagree about a
    /// window. See `ClaudeDesktopSession`.
    static func parse(
        _ root: [String: Any],
        for account: AccountKey,
        plan: String? = nil
    ) -> ProviderUsage {
        // `limits` also carries per-model windows, unlike `five_hour`/`seven_day`.
        var windows = (root["limits"] as? [[String: Any]] ?? []).compactMap(window(fromLimit:))

        if windows.isEmpty {
            windows = [("five_hour", UsageWindow.Kind.fiveHour), ("seven_day", .weekly)]
                .compactMap { key, kind -> UsageWindow? in
                    guard
                        let node = root[key] as? [String: Any],
                        let percent = number(node["utilization"])
                    else { return nil }

                    return UsageWindow(
                        id: "claudeCode.\(key)",
                        kind: kind,
                        scope: nil,
                        usedFraction: percent / 100,
                        windowSeconds: kind == .fiveHour ? 5 * 3600 : 7 * 86_400,
                        resetsAt: (node["resets_at"] as? String).flatMap(date(fromISO8601:)),
                        isExhausted: isSpent(node)
                    )
                }
        }

        var usage = ProviderUsage(
            account: account,
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: windows.isEmpty ? .unavailable(.noLimitsReported) : .live,
            plan: plan,
            creditBalance: nil
        )
        usage.productShare = productShare(in: root)
        return usage
    }

    /// `seven_day_breakdown` when present (`ProductShare`, #113).
    static func productShare(in root: [String: Any]) -> ProductShare? {
        guard
            let breakdown = root["seven_day_breakdown"] as? [String: Any],
            let rows = breakdown["rows"] as? [[String: Any]]
        else { return nil }
        return ProductShare(rows: rows, asOf: (breakdown["as_of"] as? String).flatMap(date(fromISO8601:)))
    }

    private static func window(fromLimit limit: [String: Any]) -> UsageWindow? {
        guard
            let kindName = limit["kind"] as? String,
            let percent = number(limit["percent"])
        else { return nil }

        let kind: UsageWindow.Kind
        let seconds: Int
        switch kindName {
        case "session":
            kind = .fiveHour
            seconds = 5 * 3600
        case "weekly_all", "weekly_scoped":
            kind = .weekly
            seconds = 7 * 86_400
        default:
            return nil
        }

        let scope = ((limit["scope"] as? [String: Any])?["model"] as? [String: Any])?["display_name"] as? String

        return UsageWindow(
            id: "claudeCode.\(kindName).\(scope ?? "all")",
            kind: kind,
            scope: scope,
            usedFraction: percent / 100,
            windowSeconds: seconds,
            resetsAt: (limit["resets_at"] as? String).flatMap(date(fromISO8601:)),
            isExhausted: isSpent(limit)
        )
    }

    /// `severity`'s vocabulary is loosely documented, so anything not plainly
    /// fine counts as spent (erring towards "blocked"). `locked_reason` is
    /// unambiguous.
    ///
    /// **A warning is not a block.** `severity` becomes `warning` while a limit
    /// still has room (observed at 76% used on a scoped weekly limit); the
    /// catch-all drew a full exhausted-red ring for a limit with a quarter
    /// left. Spent must stay what the provider reports.
    private static func isSpent(_ limit: [String: Any]) -> Bool {
        if limit["locked_reason"] != nil, !(limit["locked_reason"] is NSNull) { return true }

        guard let severity = (limit["severity"] as? String)?.lowercased() else { return false }
        return !["normal", "ok", "none", "healthy", "warning", "warn"].contains(severity)
    }

    private static func date(fromISO8601 text: String) -> Date? {
        let withFraction = ISO8601DateFormatter()
        withFraction.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return withFraction.date(from: text) ?? ISO8601DateFormatter().date(from: text)
    }

    private static func number(_ value: Any?) -> Double? {
        (value as? Double) ?? (value as? Int).map(Double.init) ?? (value as? NSNumber)?.doubleValue
    }

    private func readCapturedUsage() -> ProviderUsage? {
        guard
            let data = try? Data(contentsOf: cacheFile),
            let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let limits = root["rate_limits"] as? [String: Any]
        else { return nil }

        let windows = Self.capturedWindows(from: limits)
        guard !windows.isEmpty else { return nil }

        let captured = (root["capturedAt"] as? Double).map { Date(timeIntervalSince1970: $0) }
        let age = captured.map { ProviderInputs.current.now().timeIntervalSince($0) } ?? .infinity

        return ProviderUsage(
            account: AccountKey(.claudeCode),
            windows: windows,
            observedAt: captured,
            state: age <= freshFor ? .live : .stale,
            plan: nil,
            creditBalance: nil
        )
    }

    /// "Sign in to Claude Code" is wrong for someone signed in whose saved
    /// token went stale, the common case since it expires in hours and only
    /// Claude Code renews it.
    private func capturedUsageProblem(hadCredentials: Bool) -> ProviderUsage.Unavailability {
        if StatusLineHook.isInstalled { return .awaitingResponse }
        return hadCredentials ? .claudeLoginExpired : .claudeSignInRequired
    }

    /// Each window can be absent; Claude Code drops one once it has reset.
    ///
    /// **A window whose reset time has passed is dropped, not aged.** The
    /// figures only move while a session runs, so yesterday's blob holds a
    /// five-hour window that reset long ago; with an "as of" line it would
    /// still read as a limit you are inside. `UsageCache` has this rule; this
    /// route is the other source of old readings.
    private static func capturedWindows(from limits: [String: Any], now: Date = ProviderInputs.current.now()) -> [UsageWindow] {
        let known: [(key: String, kind: UsageWindow.Kind, seconds: Int)] = [
            ("five_hour", .fiveHour, 5 * 3600),
            ("seven_day", .weekly, 7 * 86_400),
            ("spend_limit", .spend, 0)
        ]

        return known.compactMap { entry in
            guard
                let node = limits[entry.key] as? [String: Any],
                let percent = StatusLineHook.percent(node["used_percentage"])
            else { return nil }

            let resets = (node["resets_at"] as? Double).map { Date(timeIntervalSince1970: $0) }
                ?? (node["resets_at"] as? Int).map { Date(timeIntervalSince1970: Double($0)) }

            guard resets ?? .distantFuture > now else { return nil }

            return UsageWindow(
                id: "claudeCode.\(entry.key)",
                kind: entry.kind,
                scope: nil,
                usedFraction: percent / 100,
                windowSeconds: entry.seconds,
                resetsAt: resets
            )
        }
    }
}
