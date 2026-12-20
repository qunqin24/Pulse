// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Reads the Grok account's usage.
///
/// The same borrowing the two CLI routes do: Grok Build's CLI stores an OIDC
/// login in `~/.grok/auth.json`, and this asks the CLI's own proxy with it —
/// `GET cli-chat-proxy.grok.com/v1/billing?format=credits`. For the **primary**
/// account nothing is held here; a second account signed in to through
/// `OAuthLogin` reaches the same two endpoints with the token Pulse holds for
/// it, and never looks at the CLI's file.
///
/// **What comes back is the account's pool, not the CLI's.** Since June 2026 a
/// paid plan spends one weekly pool across every Grok product (web chat,
/// Imagine, voice, API, Grok Build); `productUsage` lists `GrokChat` beside
/// `GrokTasks`. So the ring is what the xAI *account* spent this week, hence
/// Grok rather than Grok Build. The breakdown is shares of one pool; separate
/// windows would claim four limits where there is one.
///
/// **An absent percentage means zero, read off this reply**: the payload is
/// proto3 JSON with implicit presence, so a zero is left out (`GrokChat` has no
/// `usagePercent` while `GrokTasks` does). Treating it as "no reading" would
/// blank the ring for the first hours of every week.
///
/// Neither endpoint is public API (the CLI calls them). The stored token lasts
/// about six hours and only the CLI renews it, so an aged-out login is
/// reported rather than worked around.
struct GrokUsageService: Sendable {
    var authFile: URL = URL(fileURLWithPath: ProviderInputs.current.home())
        .appending(path: ".grok/auth.json")

    var billingEndpoint = URL(string: "https://cli-chat-proxy.grok.com/v1/billing?format=credits")!

    var settingsEndpoint = URL(string: "https://cli-chat-proxy.grok.com/v1/settings")!

    func fetch() async -> ProviderUsage {
        switch storedLogin() {
        case .none:
            return .unavailable(.grok, reason: .grokSignInRequired)
        case .expired:
            return .unavailable(.grok, reason: .grokLoginExpired)
        case .usable(let token):
            return await fetch(token: token)
        }
    }

    /// An account Pulse signed in to itself; `~/.grok/auth.json` belongs to the
    /// CLI's account, so there is no route to choose.
    func fetch(account: AccountKey, token: String) async -> ProviderUsage {
        await fetch(token: token, for: account)
    }

    private func fetch(token: String, for account: AccountKey = AccountKey(.grok)) async -> ProviderUsage {
        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request(billingEndpoint, token: token)) else {
            return .unavailable(account, reason: .unreachable)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .unavailable(account, reason: account.isPrimary ? .grokLoginExpired : .signedOut)
        case 429: return .unavailable(account, reason: .rateLimited)
        default: return .unavailable(account, reason: .serverError)
        }

        guard let reply = try? JSONDecoder().decode(Billing.self, from: data),
              let config = reply.config
        else {
            return .unavailable(account, reason: .unreadableReply)
        }

        guard let window = Self.window(from: config) else {
            return .unavailable(account, reason: .noLimitsReported)
        }

        return ProviderUsage(
            account: account,
            windows: [window],
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: await plan(token: token),
            // `prepaidBalance` and `onDemandCap` have an unnamed unit, and the
            // cap is an allowance, not a balance (as Antigravity).
            creditBalance: nil
        )
    }

    private func request(_ url: URL, token: String) -> URLRequest {
        var request = URLRequest(url: url)
        request.timeoutInterval = 15
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        // What the CLI sends; without it the proxy answers the enterprise
        // shape, whose `monthlyLimit` is zero on a personal plan.
        request.setValue("xai-grok-cli", forHTTPHeaderField: "x-xai-token-auth")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        return request
    }

    /// A second call (the billing reply names no plan), optional enrichment on
    /// a short budget: a stalled settings call must not hold back figures
    /// already in hand. Only the plan-shaped field is read.
    private func plan(token: String) async -> String? {
        var request = request(settingsEndpoint, token: token)
        request.timeoutInterval = 4

        guard
            let (data, response) = try? await NetworkSession.shared.recordedData(for: request),
            (response as? HTTPURLResponse)?.statusCode == 200,
            let settings = try? JSONDecoder().decode(Settings.self, from: data)
        else { return nil }

        return Self.planName(from: settings)
    }

    /// Internal so a test can drive it without a network call; do not tidy it back.
    static func planName(from settings: Settings) -> String? {
        guard let tier = settings.subscriptionTierDisplay?.trimmingCharacters(in: .whitespacesAndNewlines),
              !tier.isEmpty
        else { return nil }
        return tier
    }

    /// Internal rather than private so `GrokParsingTests` can decode fixtures
    /// into it directly. Do not tidy it back.
    struct Billing: Decodable {
        struct Period: Decodable {
            let start: String?
            let end: String?
        }

        struct Config: Decodable {
            let currentPeriod: Period?
            /// **Gone**, 0...100. Omitted when zero.
            let creditUsagePercent: Double?
            let billingPeriodStart: String?
            let billingPeriodEnd: String?
        }

        let config: Config?
    }

    /// Internal rather than private so `GrokParsingTests` can decode fixtures
    /// into it directly. Do not tidy it back.
    struct Settings: Decodable {
        let subscriptionTierDisplay: String?

        enum CodingKeys: String, CodingKey {
            case subscriptionTierDisplay = "subscription_tier_display"
        }
    }

    /// Both period ends are stated, so the length is measured, not assumed from
    /// the name (`reportsLength` true). `currentPeriod` is preferred over the
    /// flat `billingPeriod*` pair as it says which period is *current*.
    /// Internal so `GrokParsingTests` can drive it; do not tidy it back.
    static func window(from config: Billing.Config) -> UsageWindow? {
        guard
            let start = date(from: config.currentPeriod?.start ?? config.billingPeriodStart),
            let end = date(from: config.currentPeriod?.end ?? config.billingPeriodEnd),
            end > start
        else { return nil }

        let seconds = Int(end.timeIntervalSince(start).rounded())

        // An omitted percentage is a dropped zero, but only inside a running
        // period; an ended one says nothing about the next, and 0% would show
        // an empty pool as full.
        let now = ProviderInputs.current.now()
        guard let percent = config.creditUsagePercent ?? ((start...end).contains(now) ? 0 : nil) else {
            return nil
        }

        return UsageWindow(
            id: "grok-pool",
            kind: kind(seconds: seconds),
            scope: nil,
            usedFraction: min(max(percent / 100, 0), 1),
            windowSeconds: seconds,
            resetsAt: end,
            // Grok's own figure says the pool is gone; an omitted percentage
            // never reaches it.
            isExhausted: percent >= 100
        )
    }

    /// Named from the measured length, not the `type` string, which is theirs to
    /// rename; an unfamiliar length gets a heading from its duration. Internal
    /// so `GrokParsingTests` can drive it; do not tidy it back.
    static func kind(seconds: Int) -> UsageWindow.Kind {
        switch seconds {
        case 6 * 86_400...8 * 86_400: .weekly
        case 27 * 86_400...32 * 86_400: .monthly
        default: .other(seconds: seconds)
        }
    }

    /// Internal so `GrokParsingTests` can pattern-match on it; do not tidy it back.
    enum Login {
        case none
        case expired
        case usable(String)
    }

    /// The file is keyed by issuer and client id, may hold several entries, and
    /// the freshest unexpired one is taken. An aged-out entry is kept as
    /// evidence: "login gone stale" differs from "never signed in".
    ///
    /// Internal so `GrokParsingTests` can drive the multi-entry selection from a
    /// fixture; do not tidy it back.
    func storedLogin() -> Login {
        guard
            let data = try? Data(contentsOf: authFile),
            let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return .none }

        var sawEntry = false
        var best: (token: String, expiry: Date)?

        for case let entry as [String: Any] in root.values {
            guard let token = entry["key"] as? String, !token.isEmpty else { continue }
            sawEntry = true

            // No expiry is not expired; the service decides. A last resort that
            // **cannot outrank a dated one**: at `.distantFuture` it won every
            // comparison and used the wrong token, so it is `.distantPast`.
            guard let expiry = Self.date(from: entry["expires_at"] as? String) else {
                if best == nil { best = (token, .distantPast) }
                continue
            }
            guard expiry > ProviderInputs.current.now() else { continue }
            if best == nil || expiry > best!.expiry { best = (token, expiry) }
        }

        if let best { return .usable(best.token) }
        return sawEntry ? .expired : .none
    }

    /// Per call (`ISO8601DateFormatter` is not `Sendable`). Stamps carry
    /// fractional seconds and a `+00:00` offset rather than `Z`.
    private static func date(from text: String?) -> Date? {
        guard let text else { return nil }

        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = formatter.date(from: text) { return date }

        formatter.formatOptions = [.withInternetDateTime]
        return formatter.date(from: text)
    }
}
