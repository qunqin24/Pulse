// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// TrustedRouter, an OpenAI-compatible gateway: the spending limits set on
/// the API key, each with what is left of it.
///
/// Read with an inference key the user pastes, from TrustedRouter's own
/// "inspect the current key" route, `GET https://api.trustedrouter.com/v1/key`
/// (trustedrouter.com/docs). The reply is OpenRouter's `/key` shape plus an
/// integer microdollar copy of every money field; only the microdollar
/// fields are read. The shape is second-hand — from TrustedRouter's own
/// open-source serializer and CodexBar's plugin, not from a captured reply —
/// and the fixture in the tests says so.
///
/// A key can carry up to four limits: one overall, and one each for the UTC
/// day, ISO week and calendar month, the last three with a stated reset. Each
/// becomes a row from the limit and the remaining amount the reply states.
/// A key with no limit is spend and nothing else, which Pulse has no place
/// for, so it reads as no limits reported. The account's credit balance
/// needs a management key on another host and is not asked for.
extension ProviderProfile {
    static let trustedRouter = ProviderProfile(
        displayName: "TrustedRouter",
        billing: .api,
        iconResource: "extension",
        credential: .apiKey(optional: false),
        accessDescription: { .localized("Uses only the API key you enter in Settings. No Keychain prompt.") },
        keySubtitle: { .localized("An inference API key from trustedrouter.com. Stored encrypted on this Mac.") },
        spendingIsWatchedLocally: false,
        setupSlug: "trustedrouter",
        fetch: { await TrustedRouterUsageService.fetch($0) }
    )
}

enum TrustedRouterUsageService {
    static let endpoint = URL(string: "https://api.trustedrouter.com/v1/key")!

    static func fetch(_ context: ProfileContext, session: URLSession? = nil) async -> ProviderUsage {
        guard let key = context.trimmedCredential else { return context.unavailable(.apiKeyMissing) }
        switch await ProfileHTTP.data(for: ProfileHTTP.bearer(endpoint, token: key), session: session) {
        case .failure(let reason):
            return context.unavailable(reason)
        case .success(let data):
            return reading(from: data, context: context)
        }
    }

    // MARK: - Reading the reply

    /// Money in whole microdollars, 1 USD = 1,000,000. A fraction, a string
    /// or anything else fails the decode, and with it the reply: a figure
    /// that is not what TrustedRouter writes is not read as something else.
    private struct Reply: Decodable {
        struct Key: Decodable {
            let limit: Int?
            let limitRemaining: Int?
            let daily: Int?
            let dailyRemaining: Int?
            let dailyResetsAt: String?
            let weekly: Int?
            let weeklyRemaining: Int?
            let weeklyResetsAt: String?
            let monthly: Int?
            let monthlyRemaining: Int?
            let monthlyResetsAt: String?
            /// True when the limits only send an email and never stop a call.
            let budgetAlertOnly: Bool?

            enum CodingKeys: String, CodingKey {
                case limit = "limit_microdollars"
                case limitRemaining = "limit_remaining_microdollars"
                case daily = "limit_daily_microdollars"
                case dailyRemaining = "limit_daily_remaining_microdollars"
                case dailyResetsAt = "limit_daily_resets_at"
                case weekly = "limit_weekly_microdollars"
                case weeklyRemaining = "limit_weekly_remaining_microdollars"
                case weeklyResetsAt = "limit_weekly_resets_at"
                case monthly = "limit_monthly_microdollars"
                case monthlyRemaining = "limit_monthly_remaining_microdollars"
                case monthlyResetsAt = "limit_monthly_resets_at"
                case budgetAlertOnly = "budget_alert_only"
            }
        }

        let data: Key?
    }

    static func reading(from data: Data, context: ProfileContext, now: Date = Date()) -> ProviderUsage {
        guard let reply = try? JSONDecoder().decode(Reply.self, from: data), let key = reply.data
        else { return context.unavailable(.unreadableReply) }
        // A negative amount is not one TrustedRouter writes.
        let figures = [key.limit, key.limitRemaining, key.daily, key.dailyRemaining,
                       key.weekly, key.weeklyRemaining, key.monthly, key.monthlyRemaining]
        guard figures.allSatisfy({ ($0 ?? 0) >= 0 }) else { return context.unavailable(.unreadableReply) }
        // The overall limit always comes with what is left of it; one without
        // the other is a reply Pulse does not understand.
        guard (key.limit == nil) == (key.limitRemaining == nil) else { return context.unavailable(.unreadableReply) }

        let enforced = key.budgetAlertOnly != true
        let windows = [
            // Counted against the key's whole life unless it is changed; no
            // reset is stated, so the length is only a sort key.
            window(id: "trustedRouter.limit", kind: .spend, limit: key.limit, remaining: key.limitRemaining,
                   seconds: 30 * 86_400, reportsLength: false, resetsAt: nil, enforced: enforced),
            window(id: "trustedRouter.daily", kind: .daily, limit: key.daily, remaining: key.dailyRemaining,
                   seconds: 86_400, reportsLength: true,
                   resetsAt: ProfileHTTP.date(key.dailyResetsAt), enforced: enforced),
            window(id: "trustedRouter.weekly", kind: .weekly, limit: key.weekly, remaining: key.weeklyRemaining,
                   seconds: 7 * 86_400, reportsLength: true,
                   resetsAt: ProfileHTTP.date(key.weeklyResetsAt), enforced: enforced),
            // A calendar month, 28 to 31 days: thirty only orders the rows.
            window(id: "trustedRouter.monthly", kind: .monthly, limit: key.monthly, remaining: key.monthlyRemaining,
                   seconds: 30 * 86_400, reportsLength: false,
                   resetsAt: ProfileHTTP.date(key.monthlyResetsAt), enforced: enforced),
        ].compactMap { $0 }

        guard !windows.isEmpty else { return context.unavailable(.noLimitsReported) }
        return context.reading(windows, at: now)
    }

    /// One limit, from its size and what the reply says is left. Nothing
    /// without both, and nothing for a limit of zero, which has no share to
    /// draw. The remainder already leaves out spend held for calls still
    /// running, so it is taken as written, not worked out again.
    private static func window(
        id: String,
        kind: UsageWindow.Kind,
        limit: Int?,
        remaining: Int?,
        seconds: Int,
        reportsLength: Bool,
        resetsAt: Date?,
        enforced: Bool
    ) -> UsageWindow? {
        guard let limit, limit > 0, let remaining else { return nil }
        let left = min(remaining, limit)
        let used = limit - left
        return UsageWindow(
            id: id,
            kind: kind,
            scope: nil,
            usedFraction: Double(used) / Double(limit),
            windowSeconds: seconds,
            resetsAt: resetsAt,
            reportsLength: reportsLength,
            // Nothing left of a limit that stops calls is TrustedRouter's own
            // figure for a spent key. An alert-only limit stops nothing, so
            // at 100% it is full, not spent: the verdict is TrustedRouter's
            // both ways.
            isExhausted: enforced && left == 0,
            reportsExhaustion: true,
            amounts: .init(
                used: dollars(used),
                remaining: dollars(left),
                limit: dollars(limit),
                currency: "USD"
            )
        )
    }

    static func dollars(_ microdollars: Int) -> Double {
        Double(microdollars) / 1_000_000
    }
}
