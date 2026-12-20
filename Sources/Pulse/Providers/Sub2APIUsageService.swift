// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// A sub2api deployment's own accounting, read with a group API key.
///
/// sub2api is an open-source gateway people run themselves, re-selling their
/// Claude, Codex, Gemini and Grok subscriptions as an OpenAI-shaped API. The
/// field names below are what such a gateway answers with.
///
/// One route, `GET {address}/v1/usage`, with the group key as a bearer token;
/// no model requests are made.
///
/// **The address is the reader's**, so Pulse can be pointed at any host. It is
/// checked before a key is attached (`usageURL(from:)`): HTTPS, except on a
/// private network.
///
/// The reply carries whichever of four shapes the key's group is configured
/// for, and a key usually has exactly one:
///
/// ```json
/// { "isValid": true, "planName": "…", "unit": "USD",
///   "balance": 16.34, "remaining": 16.34,            // wallet
///   "quota": { "limit": 50, "used": 12, "remaining": 38 },
///   "subscription": { "daily_usage_usd": 3, "daily_limit_usd": 10, … },
///   "rate_limits": [ { "window": "5h", "limit": 100, "used": 9,
///                      "remaining": 91, "reset_at": "…" } ] }
/// ```
///
/// **A wallet is money, not an allowance**, so it draws no percentage (as
/// DeepSeek's `.balanceOnly`); the rail shows the money. The other three
/// shapes state their own denominators and are ordinary windows.
struct Sub2APIUsageService: Sendable {
    let enteredKey: String?
    /// As typed. No default: every one is somebody else's server.
    let address: String?
    /// The first account, or one added in Settings (`Provider.addsAccountsByAddress`).
    /// Every reading, failures included, carries it.
    var account = AccountKey(.sub2api)

    /// Stamped with deployment and key so another server's cached reading never
    /// stands in for this one's failure (`ProviderUsage.requiresScopeMatch`).
    /// Moving deployments used to leave the old balance on the ring, stale, for
    /// up to a day.
    func fetch() async -> ProviderUsage {
        var usage = await read()
        usage.sourceScope = GatewayAddress.scope(of: address, key: enteredKey)
        return usage
    }

    private func read() async -> ProviderUsage {
        guard let key = enteredKey.flatMap({ $0.isEmpty ? nil : $0 }) else {
            return .unavailable(account, reason: .apiKeyMissing)
        }

        let typed = (address ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !typed.isEmpty else {
            return .unavailable(account, reason: .serverAddressMissing)
        }
        guard let endpoint = Self.usageURL(from: typed) else {
            return .unavailable(account, reason: .serverAddressRefused)
        }

        var request = URLRequest(url: endpoint)
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request) else {
            return .unavailable(account, reason: .unreachable)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .unavailable(account, reason: .apiKeyRefused)
        case 429: return .unavailable(account, reason: .rateLimited)
        default: return .unavailable(account, reason: .serverError)
        }

        guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
            return .unavailable(account, reason: .unreadableReply)
        }

        // It answers 200 and refuses in the body.
        if reply.isValid == false {
            return .unavailable(account, reason: .apiKeyRefused)
        }

        let windows = Self.windows(from: reply)
        let wallet = Self.wallet(from: reply)

        guard !windows.isEmpty || wallet != nil else {
            return .unavailable(account, reason: .noLimitsReported)
        }

        return ProviderUsage(
            account: account,
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: reply.planName.flatMap { $0.isEmpty ? nil : $0 },
            creditBalance: wallet.map(Self.money),
            creditRemaining: wallet
        )
    }

    /// The rules are `GatewayAddress`'s. sub2api's own are the route and the
    /// two suffixes a reader may have typed: the root, or the route tested
    /// with curl.
    static func usageURL(from typed: String) -> URL? {
        GatewayAddress.url(from: typed, path: "/v1/usage", trimming: ["/v1", "/v1/usage"])
    }

    struct Reply: Decodable {
        struct Quota: Decodable {
            let limit: Double?
            let used: Double?
            let remaining: Double?
            let unit: String?
        }

        /// **No boundaries are reported** (how much has gone, never when a
        /// period turns over), so these windows state no length and no reset.
        struct Subscription: Decodable {
            let dailyUsage: Double?
            let weeklyUsage: Double?
            let monthlyUsage: Double?
            let dailyLimit: Double?
            let weeklyLimit: Double?
            let monthlyLimit: Double?

            enum CodingKeys: String, CodingKey {
                case dailyUsage = "daily_usage_usd"
                case weeklyUsage = "weekly_usage_usd"
                case monthlyUsage = "monthly_usage_usd"
                case dailyLimit = "daily_limit_usd"
                case weeklyLimit = "weekly_limit_usd"
                case monthlyLimit = "monthly_limit_usd"
            }
        }

        struct RateLimit: Decodable {
            /// `5h`, `1d`, `7d`: also the only statement of the length.
            let window: String?
            let limit: Double?
            let used: Double?
            let remaining: Double?
            let resetAt: String?

            enum CodingKeys: String, CodingKey {
                case window, limit, used, remaining
                case resetAt = "reset_at"
            }
        }

        let isValid: Bool?
        let planName: String?
        let balance: Double?
        let remaining: Double?
        let unit: String?
        let quota: Quota?
        let subscription: Subscription?
        let rateLimits: [RateLimit]?

        enum CodingKeys: String, CodingKey {
            case isValid, planName, balance, remaining, unit, quota, subscription
            case rateLimits = "rate_limits"
        }
    }

    /// **Nothing here is inferred.** A missing, zero or non-finite limit gives
    /// no window, and the wallet none because money is not an allowance.
    static func windows(from reply: Reply) -> [UsageWindow] {
        var windows: [UsageWindow] = []

        // Rolling windows are the only ones with a reset, so a drawable clock.
        for rate in reply.rateLimits ?? [] {
            guard
                let label = rate.window?.trimmingCharacters(in: .whitespaces), !label.isEmpty,
                let seconds = self.seconds(of: label),
                let fraction = self.fraction(used: rate.used, limit: rate.limit)
            else { continue }

            windows.append(UsageWindow(
                id: "rate.\(label.lowercased())",
                kind: kind(ofLength: seconds),
                scope: nil,
                usedFraction: fraction,
                windowSeconds: seconds,
                resetsAt: date(rate.resetAt),
                // The label *is* the length, so it may be divided by.
                reportsLength: true,
                isExhausted: isSpent(rate.remaining)
            ))
        }

        if let quota = reply.quota, let fraction = fraction(used: quota.used, limit: quota.limit) {
            windows.append(UsageWindow(
                id: "quota",
                kind: .spend,
                scope: nil,
                usedFraction: fraction,
                // No period: thirty days is only a sort key (`reportsLength` false).
                windowSeconds: 30 * 86_400,
                resetsAt: nil,
                reportsLength: false,
                isExhausted: isSpent(quota.remaining)
            ))
        }

        if let subscription = reply.subscription {
            let periods: [(String, UsageWindow.Kind, Int, Double?, Double?)] = [
                ("daily", .daily, 86_400, subscription.dailyUsage, subscription.dailyLimit),
                ("weekly", .weekly, 7 * 86_400, subscription.weeklyUsage, subscription.weeklyLimit),
                ("monthly", .monthly, 30 * 86_400, subscription.monthlyUsage, subscription.monthlyLimit),
            ]
            for (id, kind, seconds, used, limit) in periods {
                guard let fraction = fraction(used: used, limit: limit) else { continue }
                windows.append(UsageWindow(
                    id: "subscription.\(id)",
                    kind: kind,
                    scope: nil,
                    usedFraction: fraction,
                    windowSeconds: seconds,
                    // Named period, no turnover: a name and sort order only.
                    resetsAt: nil,
                    reportsLength: false
                ))
            }
        }

        return windows.sorted { $0.windowSeconds < $1.windowSeconds }
    }

    /// A count and `h` or `d`, so `3h` is read. **Not `m`**: it could be a month
    /// or a minute, and read as minutes a `1m` window drew a sixty-second clock.
    static func seconds(of window: String) -> Int? {
        let text = window.lowercased()
        guard let unit = text.last, let count = Int(text.dropLast()), count > 0 else { return nil }
        switch unit {
        case "h": return count * 3_600
        case "d": return count * 86_400
        default: return nil
        }
    }

    static func kind(ofLength seconds: Int) -> UsageWindow.Kind {
        switch seconds {
        case 5 * 3_600: .fiveHour
        case 86_400: .daily
        case 7 * 86_400: .weekly
        default: .other(seconds: seconds)
        }
    }

    /// **A limit of zero is not a limit**: dividing gives infinity, clamped to
    /// a full ring, reporting spent on a field left blank.
    static func fraction(used: Double?, limit: Double?) -> Double? {
        guard
            let limit, limit.isFinite, limit > 0,
            let used, used.isFinite
        else { return nil }
        return min(max(used / limit, 0), 1)
    }

    /// Its own `remaining`, not the arithmetic above: absent says nothing, and
    /// zero would mark a limit spent on silence.
    static func isSpent(_ remaining: Double?) -> Bool {
        guard let remaining, remaining.isFinite else { return false }
        return remaining <= 0
    }

    /// Root `remaining` is the wallet in a wallet group and the remainder of
    /// something else otherwise, so it is money only with no quota and no
    /// subscription.
    static func wallet(from reply: Reply) -> ProviderUsage.CreditAmount? {
        let walletOnly = reply.quota == nil && reply.subscription == nil
        guard
            let amount = reply.balance ?? (walletOnly ? reply.remaining : nil),
            amount.isFinite,
            let currency = self.currency(reply)
        else { return nil }
        return .init(amount: amount, currency: currency)
    }

    /// **Nil rather than a default**: a credits `unit` is not a currency. A
    /// missing unit is USD, as sub2api's own dashboard assumes.
    static func currency(_ reply: Reply) -> String? {
        let unit = (reply.unit ?? reply.quota?.unit)?
            .trimmingCharacters(in: .whitespaces)
            .uppercased()
        guard let unit, !unit.isEmpty else { return "USD" }
        guard unit.count == 3, unit.allSatisfy({ $0.isASCII && $0.isLetter }) else { return nil }
        return unit
    }

    static func money(_ wallet: ProviderUsage.CreditAmount) -> String {
        wallet.amount.formatted(Money.reportedStyle(wallet.currency))
    }

    /// Per call (`ISO8601DateFormatter` is not `Sendable`); both fractional and
    /// whole seconds are tried.
    static func date(_ text: String?) -> Date? {
        guard let text, !text.isEmpty else { return nil }
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = formatter.date(from: text) { return date }

        formatter.formatOptions = [.withInternetDateTime]
        return formatter.date(from: text)
    }

    static func storedKey() -> String? { APIKeyStore.key(for: .sub2api) }
}
