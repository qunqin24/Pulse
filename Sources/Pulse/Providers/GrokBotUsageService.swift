// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Grok Bot's weekly allowance.
///
/// **A ring of its own, though the credential is Cursor's.** Grok Bot is xAI's,
/// sold through Cursor and billed to the Cursor account. For the primary
/// account Pulse prefers a Cursor web sign-in saved in Settings
/// (`AccountCredentialStore` via `CursorWebLogin`), falling back to the login
/// the editor stored (`CursorAppLogin`). It is a separate weekly allowance, not
/// a share of the monthly bill, so it has its own rail place; as a fourth row
/// on Cursor's card users asked "where is Grok Bot" while looking at the
/// *other* Grok pane.
///
/// **It is the other Grok.** `GrokUsageService` reads the SuperGrok weekly pool
/// across xAI products; this reads an allowance that comes with a Cursor
/// subscription. Two bills, one brand: no shared credential, endpoint or mark.
///
/// `POST cursor.com/api/dashboard/get-sand-usage-status` (Cursor's protocol
/// calls Grok Bot "Sand"). Not public API; can change without notice.
struct GrokBotUsageService: Sendable {
    private static let endpoint =
        URL(string: "https://cursor.com/api/dashboard/get-sand-usage-status")!

    /// A Pulse-kept web sign-in wins over the editor's database, and an expired
    /// or refused one never silently falls back to the editor's login.
    enum PrimarySession: Equatable, Sendable {
        case session(CursorAppLogin.Session, usesStoredLogin: Bool)
        case unavailable(ProviderUsage.Unavailability)
    }

    static func primarySession(
        storedLogin: AccountCredentials?,
        storeUnreadable: Bool = false,
        cursorLogin: () -> CursorAppLogin.Load = CursorAppLogin.load
    ) -> PrimarySession {
        // Pulse's store may hold another Cursor account's login than the
        // editor's; falling back would read someone else's allowance.
        if storeUnreadable { return .unavailable(.signedOut) }
        if let storedLogin {
            guard let session = CursorAppLogin.session(from: storedLogin.accessToken) else {
                return .unavailable(.signedOut)
            }
            return .session(session, usesStoredLogin: true)
        }

        switch cursorLogin() {
        case .token(let token):
            guard let built = CursorAppLogin.session(from: token) else {
                return .unavailable(.cursorLoginExpired)
            }
            return .session(built, usesStoredLogin: false)
        case .keychainRefused:
            return .unavailable(.cursorKeyRefused)
        // Unreadable even afresh; opening Cursor rewrites it.
        case .unreadable:
            return .unavailable(.cursorLoginExpired)
        case .absent:
            return .unavailable(.notSignedIn)
        }
    }

    static func refusedReason(usesStoredLogin: Bool) -> ProviderUsage.Unavailability {
        usesStoredLogin ? .signedOut : .cursorLoginExpired
    }

    /// An account Pulse signed in to itself; same endpoint and cookie kind,
    /// built from a different login.
    func fetch(account: AccountKey, token: String) async -> ProviderUsage {
        guard let session = CursorAppLogin.session(from: token) else {
            return .unavailable(account, reason: .signedOut)
        }
        return await fetch(session: session, for: account, usesStoredLogin: true)
    }

    func fetch(
        storedLogin: AccountCredentials? = nil,
        storeUnreadable: Bool = false,
        cursorLogin: () -> CursorAppLogin.Load = CursorAppLogin.load
    ) async -> ProviderUsage {
        switch Self.primarySession(storedLogin: storedLogin, storeUnreadable: storeUnreadable, cursorLogin: cursorLogin) {
        case .session(let session, let usesStoredLogin):
            return await fetch(session: session, for: AccountKey(.grokBot), usesStoredLogin: usesStoredLogin)
        case .unavailable(let reason):
            return .unavailable(.grokBot, reason: reason)
        }
    }

    private func fetch(
        session: CursorAppLogin.Session,
        for account: AccountKey,
        usesStoredLogin: Bool
    ) async -> ProviderUsage {
        var request = URLRequest(url: Self.endpoint)
        request.httpMethod = "POST"
        request.setValue(session.cookie, forHTTPHeaderField: "Cookie")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        // The dashboard sends it; an origin-checking endpoint refuses without.
        request.setValue("https://cursor.com", forHTTPHeaderField: "Origin")
        request.httpBody = Data("{}".utf8)
        request.timeoutInterval = 15

        // `URLSession` carries a `Cookie` header across redirects (unlike
        // `Authorization`), so they are refused, as in `CursorUsageService`.
        let configuration = NetworkSession.configured(.ephemeral)
        configuration.httpShouldSetCookies = false
        configuration.httpCookieStorage = nil
        configuration.urlCache = nil
        let http = URLSession(configuration: configuration, delegate: NoRedirects(), delegateQueue: nil)
        defer { http.invalidateAndCancel() }

        guard let (data, response) = try? await http.recordedData(for: request) else {
            return .unavailable(account, reason: .unreachable)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .unavailable(account, reason: Self.refusedReason(usesStoredLogin: usesStoredLogin))
        case 429: return .unavailable(account, reason: .rateLimited)
        default: return .unavailable(account, reason: .serverError)
        }

        guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
            return .unavailable(account, reason: .unreadableReply)
        }

        guard let window = Self.window(from: reply) else {
            return .unavailable(account, reason: Self.absence(reply))
        }

        return ProviderUsage(
            account: account,
            windows: [window],
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: reply.grokPlanLabel?.trimmingCharacters(in: .whitespacesAndNewlines)
                .nilWhenEmpty,
            // The reply prices the *upgrade* ("$500 of Grok Bot usage each week
            // with Pro+"), never what is left; an allowance is not a balance.
            creditBalance: nil
        )
    }

    /// Every field optional: a changed shape should cost the reading, not a
    /// useless decoding failure. Internal so `GrokBotParsingTests` can decode
    /// fixtures into it; do not tidy it back.
    struct Reply: Decodable {
        let currentPeriodStart: String?
        /// Absent on the account measured; some carry it now (`window(from:)`).
        let nextResetTimestampUtc: String?
        let usagePercent: Double?
        let hasNonZeroIncludedLimit: Bool?
        let includedLimitZero: Bool?
        /// A seat on the organisation's pot has no individual share.
        let usesPooledEnterpriseAllowance: Bool?
        let grokPlanLabel: String?
    }

    /// **The reply often states no reset and no length** (checked: Cursor's
    /// dashboard REST call and the Connect RPC behind it,
    /// `api2.cursor.sh/aiserver.v1.DashboardService/GetSandUsageStatus`, answer
    /// byte for byte, neither with the `nextResetTimestampUtc` a reference
    /// implementation decodes). The field is read where offered; otherwise no
    /// reset line, and the seven days are a **sort key, never a length to
    /// divide by** (`reportsLength: false`, as Kimi's rolling week). Only both
    /// `currentPeriodStart` and the reset give a length (`measuredSeconds`).
    ///
    /// That it is *weekly* is xAI's own word (docs.x.ai/grok-bot/faq).
    ///
    /// **An absent `usagePercent` is not a zero here, the opposite of
    /// `GrokUsageService`.** Grok's percentage is a proto3 scalar with implicit
    /// presence (zero dropped on the wire); this one is `opt: true` in the
    /// schema Cursor ships (`{no:3,name:"usage_percent",kind:"scalar",T:1,opt:!0}`),
    /// explicit presence, so absent means unset. The vendor's client agrees:
    /// `if (e.usesPooledEnterpriseAllowance || e.usagePercent == null || …)
    /// return null`.
    ///
    /// **Nothing included is not nothing used.** An account with no Grok Bot
    /// allowance also answers 0%, with the rest upgrade marketing; drawn
    /// literally that is a full green ring for something it lacks (the trap of
    /// Copilot's unissued quotas). The account must say it has an allowance
    /// first.
    ///
    /// Internal so `GrokBotParsingTests` can drive it; do not tidy it back.
    static func window(from reply: Reply) -> UsageWindow? {
        guard
            reply.usesPooledEnterpriseAllowance != true,
            reply.includedLimitZero != true,
            reply.hasNonZeroIncludedLimit == true,
            let percent = reply.usagePercent
        else { return nil }

        let start = reply.currentPeriodStart.flatMap(Self.date(from:))
        let end = reply.nextResetTimestampUtc.flatMap(Self.date(from:))
        let span = Self.measuredSeconds(from: start, to: end)

        return UsageWindow(
            id: "grokBot",
            kind: .weekly,
            scope: nil,
            usedFraction: min(max(percent / 100, 0), 1),
            windowSeconds: span ?? 7 * 86_400,
            resetsAt: end,
            reportsLength: span != nil,
            isExhausted: percent >= 100
        )
    }

    /// Nil unless the reply states **both** ends (#111); two stamps are a
    /// measured length, as `GrokUsageService.window` accepts. Otherwise the
    /// seven days stay a sort key: a reset is never `start + 7 days`, nor a
    /// start inferred from a reset.
    ///
    /// **Only a span of about a week**: `currentPeriodStart` has only been seen
    /// beside no reset. A span far from seven days means the stamps do not
    /// bound the same week (a billing month's start beside a weekly reset), and
    /// a clock divided by it would be wrong.
    static func measuredSeconds(from start: Date?, to end: Date?) -> Int? {
        guard let start, let end else { return nil }
        let seconds = end.timeIntervalSince(start)
        guard seconds.isFinite, (6 * 86_400...8 * 86_400).contains(seconds) else { return nil }
        return Int(seconds.rounded())
    }

    /// A plan without Grok Bot is a complete answer, and "no limits reported"
    /// would send someone looking for a fault. Internal so `GrokBotParsingTests`
    /// can drive it; do not tidy it back.
    static func absence(_ reply: Reply) -> ProviderUsage.Unavailability {
        // **A reply that said nothing is not a reply that said no**: any
        // rename would otherwise become a confident claim about the user's
        // subscription. Excluding Grok Bot is reported only when the reply
        // *says* so; one with none of these fields is unreadable. Same rule as
        // Z.ai's.
        let saidSomething = reply.usesPooledEnterpriseAllowance != nil
            || reply.includedLimitZero != nil
            || reply.hasNonZeroIncludedLimit != nil
        guard saidSomething else { return .unreadableReply }

        let entitled = reply.usesPooledEnterpriseAllowance != true
            && reply.includedLimitZero != true
            && reply.hasNonZeroIncludedLimit == true
        return entitled ? .noLimitsReported : .grokBotNotIncluded
    }

    /// Per call: `ISO8601DateFormatter` is not `Sendable`.
    private static func date(from text: String) -> Date? {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = formatter.date(from: text) { return date }

        formatter.formatOptions = [.withInternetDateTime]
        return formatter.date(from: text)
    }
}

private extension String {
    var nilWhenEmpty: String? { isEmpty ? nil : self }
}
