// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Reads Codex's usage.
///
/// The main path is Codex's own client's: the OAuth credentials in
/// `~/.codex/auth.json` against `chatgpt.com/backend-api/wham/usage`
/// (account-wide windows and per-model limits), a plain HTTPS call that works
/// even when `codex` cannot be found.
///
/// The endpoint is not public API and can change. The stored access token
/// expires and only Codex refreshes it, so when it is missing or refused this
/// falls back to `codex app-server`, which renews its own credentials.
struct CodexUsageService: Sendable {
    let server: CodexAppServer

    var authFile: URL = URL(fileURLWithPath: ProviderInputs.current.home())
        .appending(path: ".codex/auth.json")

    var endpoint = URL(string: "https://chatgpt.com/backend-api/wham/usage")!

    func fetch(source: UsageSource = .automatic) async -> ProviderUsage {
        if source == .tooling { return await fetchViaAppServer().recording(.appServer) }

        switch await fetchOverHTTP() {
        case .success(let usage):
            return usage.recording(.endpoint)
        case .needsFreshCredentials:
            // Pinned: a dead token is reported, not answered by the app server.
            let failure = ProviderUsage.unavailable(.codex, reason: .signInRequired).recording(.endpoint)
            return source == .endpoint
                ? failure
                : await fetchViaAppServer().recording(.appServer, after: failure.attempts)
        case .failed(let reason):
            return ProviderUsage.unavailable(.codex, reason: reason).recording(.endpoint)
        }
    }

    private enum HTTPOutcome {
        case success(ProviderUsage)
        case needsFreshCredentials
        case failed(ProviderUsage.Unavailability)
    }

    private func fetchOverHTTP() async -> HTTPOutcome {
        guard let credentials = loadCredentials() else { return .needsFreshCredentials }
        return await fetchOverHTTP(credentials, for: AccountKey(.codex))
    }

    /// An account Pulse signed in to itself; the app server and stored login
    /// belong to the CLI's account, so no route to choose.
    func fetch(account: AccountKey, credentials: AccountCredentials) async -> ProviderUsage {
        let borrowed = Credentials(
            accessToken: credentials.accessToken,
            accountID: credentials.accountID ?? ""
        )
        switch await fetchOverHTTP(borrowed, for: account) {
        case .success(let usage): return usage
        case .needsFreshCredentials: return .unavailable(account, reason: .signInRequired)
        case .failed(let reason): return .unavailable(account, reason: reason)
        }
    }

    private func fetchOverHTTP(_ credentials: Credentials, for account: AccountKey) async -> HTTPOutcome {
        var request = URLRequest(url: endpoint)
        request.timeoutInterval = 20
        request.setValue("Bearer \(credentials.accessToken)", forHTTPHeaderField: "Authorization")
        // Only when there is one: an empty header names no account and the
        // service may answer for another login's, under this ring.
        if !credentials.accountID.isEmpty {
            request.setValue(credentials.accountID, forHTTPHeaderField: "ChatGPT-Account-Id")
        }
        request.setValue("application/json", forHTTPHeaderField: "Accept")

        // Follows Pulse's chosen proxy; a tunnel dropping a connection fails the
        // request, so a stumble is retried first.
        for attempt in 0...Self.retryLimit {
            do {
                let (data, response) = try await NetworkSession.shared.recordedData(for: request)
                guard let http = response as? HTTPURLResponse else { return .failed(.unreachable) }

                switch http.statusCode {
                case 200:
                    guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                        return .failed(.unreadableReply)
                    }
                    return .success(Self.parseUsageResponse(root, for: account))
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
    /// usually clears.
    private static func isWorthRetrying(_ error: Error) -> Bool {
        guard let urlError = error as? URLError else { return false }

        return [
            .networkConnectionLost,
            .timedOut,
            .cannotConnectToHost,
            .cannotFindHost,
            .dnsLookupFailed
        ].contains(urlError.code)
    }

    private struct Credentials {
        let accessToken: String
        let accountID: String
    }

    private func loadCredentials() -> Credentials? {
        guard
            let data = try? Data(contentsOf: authFile),
            let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let tokens = root["tokens"] as? [String: Any],
            let token = tokens["access_token"] as? String,
            let account = tokens["account_id"] as? String
        else { return nil }

        return Credentials(accessToken: token, accountID: account)
    }

    static func parseUsageResponse(_ root: [String: Any], for account: AccountKey) -> ProviderUsage {
        var windows: [UsageWindow] = []

        let spendReached = (root["spend_control"] as? [String: Any])?["reached"] as? Bool ?? false

        if let limit = root["rate_limit"] as? [String: Any] {
            windows += Self.markingSpent(
                httpWindows(from: limit, idPrefix: "codex", scope: nil),
                // Group flags are pinned to the window actually at its limit.
                if: Self.isGroupSpent(limit)
                    || root["rate_limit_reached_type"] != nil && !(root["rate_limit_reached_type"] is NSNull)
                    || spendReached
            )
        }

        for extra in root["additional_rate_limits"] as? [[String: Any]] ?? [] {
            guard let limit = extra["rate_limit"] as? [String: Any] else { continue }
            let label = extra["limit_name"] as? String
            let key = extra["metered_feature"] as? String ?? label ?? "extra"
            windows += Self.markingSpent(
                httpWindows(from: limit, idPrefix: key, scope: label),
                if: Self.isGroupSpent(limit)
            )
        }

        let credits = creditReading(root["credits"] as? [String: Any])
        var usage = ProviderUsage(
            account: account,
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: windows.isEmpty ? .unavailable(.noLimitsReported) : .live,
            plan: (root["plan_type"] as? String).map(planName),
            creditBalance: credits.text
        )
        if ProviderInputs.current.readOnly { usage.comparisonCredits = credits.amount }
        return usage
    }

    private static func httpWindows(
        from limit: [String: Any],
        idPrefix: String,
        scope: String?
    ) -> [UsageWindow] {
        // `primary_window` and `secondary_window` are not tied to durations
        // and depend on the plan: ChatGPT Pro has no 5-hour limit, so the
        // account-wide group reports its *weekly* window as primary with no
        // secondary, while a per-model group uses primary for 5 hours. A
        // window's kind comes from its duration, never its slot, and the UI
        // draws however many come back.
        ["primary_window", "secondary_window"].compactMap { slot in
            guard
                let node = limit[slot] as? [String: Any],
                let percent = number(node["used_percent"])
            else { return nil }

            let seconds = number(node["limit_window_seconds"]).map { Int($0) }
            let resets = number(node["reset_at"]).map { Date(timeIntervalSince1970: $0) }

            return UsageWindow(
                id: "\(idPrefix).\(slot)",
                kind: seconds.map { kind(seconds: $0) } ?? .other(seconds: 0),
                scope: scope,
                usedFraction: percent / 100,
                windowSeconds: seconds ?? 0,
                resetsAt: resets
            )
        }
    }

    private func fetchViaAppServer() async -> ProviderUsage {
        do {
            let data = try await server.rateLimits()
            guard let result = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                return .unavailable(.codex, reason: .unreadableReply)
            }
            return Self.parseAppServerResponse(result)
        } catch CodexAppServer.Failure.executableNotFound {
            return .unavailable(.codex, reason: .signInRequired)
        } catch CodexAppServer.Failure.startFailed {
            return .unavailable(.codex, reason: .codexServerFailed)
        } catch CodexAppServer.Failure.timedOut {
            return .unavailable(.codex, reason: .unreachable)
        } catch CodexAppServer.Failure.server(let message) {
            let text = message.lowercased()
            let isAuth = ["auth", "login", "sign in", "unauthor", "credential"]
                .contains { text.contains($0) }
            return .unavailable(.codex, reason: isAuth ? .signInRequired : .serverError)
        } catch {
            return .unavailable(.codex, reason: .serverError)
        }
    }

    /// Names its fields differently from the HTTP endpoint.
    static func parseAppServerResponse(_ result: [String: Any]) -> ProviderUsage {
        let groups = result["rateLimitsByLimitId"] as? [String: [String: Any]]
            ?? (result["rateLimits"] as? [String: Any]).map { ["codex": $0] }
            ?? [:]

        // Account-wide group first, then per-model in a stable order.
        let ordered = groups.sorted { lhs, rhs in
            let lhsNamed = (lhs.value["limitName"] as? String) != nil
            let rhsNamed = (rhs.value["limitName"] as? String) != nil
            if lhsNamed != rhsNamed { return !lhsNamed }
            return lhs.key < rhs.key
        }

        var windows: [UsageWindow] = []
        var plan: String?
        var credits: (text: String?, amount: Double?) = (nil, nil)

        // The server's last word on whether included usage may still be spent;
        // a sibling of the groups, so it applies to all. `nil` is "unavailable",
        // not "no": clients must not infer recovery from percentages or resets.
        let ordinaryRefused = result["ordinaryUsageAllowed"] as? Bool == false

        for (key, group) in ordered {
            let scope = group["limitName"] as? String

            // **This group's windows, not every group's.** Marking the
            // accumulated array put a second group's "limit reached" on the
            // fullest window across all groups, often a healthy model group's.
            // The flag is group-scoped in Codex's protocol.
            var ofThisGroup: [UsageWindow] = ["primary", "secondary"].compactMap { slot -> UsageWindow? in
                guard
                    let node = group[slot] as? [String: Any],
                    let percent = number(node["usedPercent"])
                else { return nil }

                let minutes = number(node["windowDurationMins"]).map { Int($0) }
                let resets = number(node["resetsAt"]).map { Date(timeIntervalSince1970: $0) }

                // **Named as the HTTP route** (`primary_window`) so a limit keeps
                // its id on fallback: the pinned ring, alert memory and reset
                // watch key on it (issue #102 silently unpinned the ring).
                return UsageWindow(
                    id: "\(key).\(slot)_window",
                    kind: minutes.map { kind(seconds: $0 * 60) } ?? .other(seconds: 0),
                    scope: scope,
                    usedFraction: percent / 100,
                    windowSeconds: (minutes ?? 0) * 60,
                    resetsAt: resets
                )
            }

            ofThisGroup = Self.markingSpent(ofThisGroup, if: group["spendControlReached"] as? Bool == true
                || (group["rateLimitReachedType"].map { !($0 is NSNull) } ?? false)
                || ordinaryRefused)
            windows += ofThisGroup

            plan = plan ?? group["planType"] as? String
            if credits.text == nil { credits = creditReading(group["credits"] as? [String: Any]) }
        }

        var usage = ProviderUsage(
            account: AccountKey(.codex),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: windows.isEmpty ? .unavailable(.noLimitsReported) : .live,
            plan: plan.map(planName),
            creditBalance: credits.text
        )
        if ProviderInputs.current.readOnly { usage.comparisonCredits = credits.amount }
        return usage
    }

    private static func isGroupSpent(_ limit: [String: Any]) -> Bool {
        if limit["limit_reached"] as? Bool == true { return true }
        if limit["allowed"] as? Bool == false { return true }
        return false
    }

    /// "Limit reached" is per group but a group can hold a 5-hour and a weekly
    /// window; flagging the fullest keeps the claim as precise as possible.
    private static func markingSpent(_ windows: [UsageWindow], if spent: Bool) -> [UsageWindow] {
        guard spent,
              let fullest = windows.max(by: { $0.usedFraction < $1.usedFraction })
        else { return windows }

        return windows.map { window in
            guard window.id == fullest.id else { return window }
            var marked = window
            marked.isExhausted = true
            return marked
        }
    }

    private static func kind(seconds: Int) -> UsageWindow.Kind {
        switch seconds {
        case 18_000: .fiveHour
        case 604_800: .weekly
        default: .other(seconds: seconds)
        }
    }

    /// The API answers with an internal tier name (`prolite`, `plus`);
    /// unrecognised ones pass through as-is.
    static func planName(_ raw: String) -> String {
        switch raw.lowercased() {
        case "free": "Free"
        case "go": "Go"
        case "plus": "Plus"
        case "pro": "Pro"
        case "prolite": "Pro 5x"
        case "team": "Team"
        case "business": "Business"
        case "enterprise": "Enterprise"
        case "edu": "Edu"
        default: raw
        }
    }

    /// Codex sends a ten-place decimal string (`"2500.0000000000"`); credits,
    /// not money, so shown as a locale number with at most two places. A
    /// non-number passes through; unlimited is no balance.
    static func creditBalance(_ node: [String: Any]?) -> String? {
        creditReading(node).text
    }

    private static func creditReading(_ node: [String: Any]?) -> (text: String?, amount: Double?) {
        guard let node, node["unlimited"] as? Bool != true else { return (nil, nil) }
        let raw = node["balance"]
        let value = number(raw) ?? (raw as? String).flatMap { Double($0.trimmingCharacters(in: .whitespaces)) }
        guard let value, value.isFinite else { return (raw as? String, nil) }
        let locale = ProviderInputs.current.creditLocale ?? LocalizationSource.locale
        return (value.formatted(.number.precision(.fractionLength(0...2)).locale(locale)), value)
    }

    private static func number(_ value: Any?) -> Double? {
        (value as? Double) ?? (value as? Int).map(Double.init) ?? (value as? NSNumber)?.doubleValue
    }
}
