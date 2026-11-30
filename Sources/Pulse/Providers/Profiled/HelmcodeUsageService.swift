// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Helmcode's dashboard: the credits a billing period includes and how many
/// are spent, or, on a tenant still metered in tokens, each model's cap.
///
/// Helmcode runs the same dashboard for two tenants, each its own sign-in on
/// its own host — **Helmcode Cloud** (`cloud.helmcode.com`, API on
/// `cloud-api.helmcode.com`) and **NaN Builders** (`cloud.nan.builders`, API
/// on `cloud-api.nan.builders`) — so the site is chosen in Settings
/// (`ProviderProfile.sites`) and a session is only ever sent to its own.
///
/// Read with the dashboard's browser session, from the endpoints the
/// dashboard calls, each with the tenant's `Origin` and `Referer`:
///
/// 1. `GET /api/usage/credits`. With `enabled: true` the tenant meters in
///    credits (NaN since 10 November 2026): `usedCredits` of
///    `allowanceCredits` for the period from `periodStart` to `periodEnd`,
///    which is the billing period, not the calendar month. That is the whole
///    reading: the token caps the next endpoint still answers with are frozen
///    at the last request before the switch.
/// 2. Only on a 404 or `enabled: false` (Helmcode Cloud, at the time of
///    writing): `GET /api/usage/quota` — each model's `tokensUsed` of its
///    `cap`, reset at its `periodEnd`. The rolling tiers (`windowHours`) are
///    shown only when `GET /api/billing` says `subscription.premium: true`,
///    as CodexBar does; a billing reply that fails hides them.
///
/// **The session cookie.** Helmcode Cloud's is `__Host-session` on the API
/// host, as a CodexBar user found it in Chrome and Safari. NaN Builders'
/// has no name anyone has written down, so its session is every cookie for
/// `nan.builders` but the analytics ones (`wholeSession`). That import is
/// saved with each cookie's scope (`ImportedSession`), and each request
/// carries only what the browser would send to the API host — never a cookie
/// the dashboard or another subdomain set for itself.
///
/// The shapes are second-hand — taken from CodexBar's Helmcode plugin and its
/// fixtures (MIT), not from a captured reply — and the tests say so.
///
/// **Left out:** the credits per model and per million tokens (no place on
/// the card), a bought pack's credits (`packCredits`, which expire on a date
/// of their own and have no size to measure them against), Helmcode Cloud's
/// prepaid euro balance, and a model cap's reset when the reply gives no
/// `periodEnd` — CodexBar assumes the first of the next month, which Helmcode
/// did not say.
extension ProviderProfile {
    static let helmcodeSites = [
        Site(id: "cloud", name: "Helmcode Cloud", host: "cloud-api.helmcode.com", signIn: "cloud.helmcode.com",
             cookies: ["__Host-session"]),
        Site(id: "nanBuilders", name: "NaN Builders", host: "nan.builders", signIn: "cloud.nan.builders",
             cookies: ProviderProfile.wholeSession),
    ]

    static let helmcode = ProviderProfile(
        displayName: "Helmcode",
        iconResource: "helmcode",
        credential: .sessionCookie(host: "cloud-api.helmcode.com", cookies: ["__Host-session"]),
        accessDescription: {
            .localized("Uses a browser session you import in Settings. Importing may ask for browser Keychain access.")
        },
        keySubtitle: { .localized("Copied from your browser. Stored encrypted on this Mac.") },
        sites: helmcodeSites,
        setupSlug: "helmcode",
        fetch: { await HelmcodeUsageService.fetch($0) }
    )
}

enum HelmcodeUsageService {
    /// The tenant's registrable domain, by site: the dashboard is `cloud.` it
    /// and the API `cloud-api.` it.
    static func domain(of site: ProviderProfile.Site) -> String {
        site.id == "nanBuilders" ? "nan.builders" : "helmcode.com"
    }

    static func fetch(_ context: ProfileContext, session: URLSession? = nil, now: Date = Date()) async -> ProviderUsage {
        let site = context.site ?? ProviderProfile.helmcodeSites[0]
        let domain = domain(of: site)
        guard let saved = context.trimmedCredential,
              cookieHeader(saved, site: site, for: url("/api/usage/credits", domain: domain)) != nil
        else {
            return context.unavailable(.sessionMissing)
        }
        // Built for each request's own URL: an imported session's cookies
        // go only where the browser would send them.
        let cookie = { (url: URL) in cookieHeader(saved, site: site, for: url) }

        switch await ProfileHTTP.reply(for: request("/api/usage/credits", domain: domain, cookie: cookie),
                                       session: session) {
        case .failure(let reason):
            return context.unavailable(reason)
        case .success(let reply) where reply.status == 404:
            break
        case .success(let reply):
            switch ProfileHTTP.classify(reply, refused: .sessionExpired) {
            case .failure(let reason): return context.unavailable(reason)
            case .success(let data):
                switch Credits.read(data) {
                case .unreadable: return context.unavailable(.unreadableReply)
                case .metered(let credits): return reading(credits, context: context, now: now)
                case .notMetered: break
                }
            }
        }

        let quota: Data
        switch await ProfileHTTP.data(for: request("/api/usage/quota", domain: domain, cookie: cookie),
                                      refused: .sessionExpired, session: session) {
        case .failure(let reason): return context.unavailable(reason)
        case .success(let data): quota = data
        }
        // Best-effort, as in CodexBar: without it the rolling tiers stay
        // hidden and the monthly caps still stand.
        var billingRequest = request("/api/billing", domain: domain, cookie: cookie)
        billingRequest.timeoutInterval = 5
        let premium: Bool = switch await ProfileHTTP.data(for: billingRequest, refused: .sessionExpired,
                                                          session: session) {
        case .success(let data): isPremium(data)
        case .failure: false
        }
        return reading(quota: quota, premium: premium, context: context, now: now)
    }

    /// The pasted or imported value as the header for a request to `url`:
    /// an imported session's cookies that the browser would send there, or
    /// a pasted header with `Cookie:` taken off; either kept to the site's
    /// own cookies.
    static func cookieHeader(_ saved: String, site: ProviderProfile.Site, for url: URL) -> String? {
        guard var header = ImportedSession.header(from: saved, for: url) else { return nil }
        // One plain line: it goes into a header.
        guard header.unicodeScalars.allSatisfy({ (32...126).contains($0.value) }) else { return nil }
        if header.lowercased().hasPrefix("cookie:") {
            header = String(header.dropFirst("cookie:".count)).trimmingCharacters(in: .whitespaces)
        }
        return ProviderProfile.keep(header, cookies: site.cookies)
    }

    private static func url(_ path: String, domain: String) -> URL {
        URL(string: "https://cloud-api.\(domain)\(path)")!
    }

    private static func request(_ path: String, domain: String, cookie: (URL) -> String?) -> URLRequest {
        let url = url(path, domain: domain)
        var request = URLRequest(url: url)
        // Nothing the browser would send to this path goes as no cookie,
        // which the API refuses like an expired session.
        if let cookie = cookie(url) { request.setValue(cookie, forHTTPHeaderField: "Cookie") }
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("https://cloud.\(domain)", forHTTPHeaderField: "Origin")
        request.setValue("https://cloud.\(domain)/dashboard", forHTTPHeaderField: "Referer")
        request.timeoutInterval = 15
        return request
    }

    // MARK: - Credits

    struct Credits: Equatable {
        let allowance: Double
        let used: Double
        let remaining: Double?
        let packCredits: Double?
        let periodStart: Date?
        let periodEnd: Date?

        enum Answer: Equatable {
            case metered(Credits)
            /// `enabled: false`: this tenant still meters in tokens.
            case notMetered
            case unreadable
        }

        /// A reply without the `enabled` flag, or a metered one without its
        /// two figures, is unreadable — never a reason to fall back to the
        /// frozen token caps.
        static func read(_ data: Data) -> Answer {
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let enabled = object["enabled"] as? NSNumber, CFGetTypeID(enabled) == CFBooleanGetTypeID()
            else { return .unreadable }
            guard enabled.boolValue else { return .notMetered }
            guard let allowance = figure(object["allowanceCredits"]), let used = figure(object["usedCredits"])
            else { return .unreadable }
            return .metered(Credits(
                allowance: allowance,
                used: used,
                remaining: figure(object["remainingCredits"]),
                packCredits: figure(object["packCredits"]),
                periodStart: ProfileHTTP.date(object["periodStart"] as? String),
                periodEnd: ProfileHTTP.date(object["periodEnd"] as? String)
            ))
        }
    }

    static func reading(_ credits: Credits, context: ProfileContext, now: Date = Date()) -> ProviderUsage {
        // An allowance of nothing is no allowance to measure against.
        guard credits.allowance > 0 else { return context.unavailable(.noLimitsReported) }

        // The period's length only when both ends are stated.
        var seconds = 30 * 86_400
        var stated = false
        if let start = credits.periodStart, let end = credits.periodEnd, end > start,
           let length = UsageWindow.length(Int(end.timeIntervalSince(start).rounded()), unitSeconds: 1) {
            seconds = length
            stated = true
        }
        // Spent only on Helmcode's own figure for what is left, and not while
        // a bought pack still holds credits.
        let spent = (credits.remaining.map { $0 <= 0 } ?? false) && (credits.packCredits ?? 0) <= 0
        var window = UsageWindow(
            id: "helmcode.credits",
            kind: .credits,
            scope: nil,
            usedFraction: credits.used / credits.allowance,
            windowSeconds: seconds,
            resetsAt: credits.periodEnd,
            reportsLength: stated,
            isExhausted: spent,
            // Helmcode's verdict both ways once it states what is left or a
            // pack: the plan used up with a pack left is full, not spent.
            // With neither, 100% reads as spent, as for any provider.
            reportsExhaustion: credits.remaining != nil || (credits.packCredits ?? 0) > 0
        )
        window.amounts = .init(used: credits.used, remaining: credits.remaining, limit: credits.allowance)
        return context.reading([window], at: now)
    }

    // MARK: - Token caps

    private struct Quota: Decodable {
        let models: [Model]
    }

    private struct Model: Decodable {
        let model: String
        let cap: Double?
        let tokensUsed: Double?
        let remaining: Double?
        let periodEnd: String?
        let windowHours: Int?
    }

    static func isPremium(_ data: Data) -> Bool {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let subscription = object["subscription"] as? [String: Any],
              let premium = subscription["premium"] as? NSNumber, CFGetTypeID(premium) == CFBooleanGetTypeID()
        else { return false }
        return premium.boolValue
    }

    static func reading(quota data: Data, premium: Bool, context: ProfileContext, now: Date = Date()) -> ProviderUsage {
        guard let quota = try? JSONDecoder().decode(Quota.self, from: data) else {
            return context.unavailable(.unreadableReply)
        }

        let windows = quota.models.compactMap { model -> UsageWindow? in
            // A cap of nothing is an unlimited model: no share to draw.
            guard let cap = model.cap, cap.isFinite, cap > 0,
                  let used = model.tokensUsed, used.isFinite, used >= 0
            else { return nil }
            let kind: UsageWindow.Kind
            let seconds: Int
            let stated: Bool
            if let hours = model.windowHours {
                // A rolling tier, shown only to a premium subscription, and
                // only with a length Pulse can hold.
                guard premium, let length = UsageWindow.length(hours, unitSeconds: 3_600) else { return nil }
                kind = length == 5 * 3_600 ? .fiveHour : .other(seconds: length)
                seconds = length
                stated = true
            } else {
                // The month's cap: its reset is stated, its length is not.
                kind = .monthly
                seconds = 30 * 86_400
                stated = false
            }
            return UsageWindow(
                id: "helmcode.model.\(model.model)",
                kind: kind,
                scope: model.model,
                usedFraction: used / cap,
                windowSeconds: seconds,
                resetsAt: ProfileHTTP.date(model.periodEnd),
                reportsLength: stated,
                isExhausted: model.remaining.map { $0 <= 0 } ?? false
            )
        }
        guard !windows.isEmpty else { return context.unavailable(.noLimitsReported) }
        return context.reading(windows, at: now)
    }

    /// A finite, non-negative number, or no figure.
    private static func figure(_ value: Any?) -> Double? {
        guard let number = value as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID() else { return nil }
        let double = number.doubleValue
        return double.isFinite && double >= 0 ? double : nil
    }
}
