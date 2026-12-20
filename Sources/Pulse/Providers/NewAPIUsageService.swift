// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// A New API deployment's remaining credit, read with an `sk-` key.
///
/// [New API](https://github.com/QuantumNous/new-api), which most self-run
/// relays are built on, answers the **OpenAI-compatible billing routes**; the
/// key is the one already in the reader's client config.
///
/// Three requests, run together. The first two carry the key:
///
/// ```
/// GET {root}/v1/dashboard/billing/subscription   → hard_limit_usd, access_until
/// GET {root}/v1/dashboard/billing/usage          → total_usage
/// GET {root}/api/status                          → quota_display_type   (no key)
/// ```
///
/// ```json
/// { "object": "billing_subscription", "has_payment_method": true,
///   "soft_limit_usd": 25, "hard_limit_usd": 25,
///   "system_hard_limit_usd": 25, "access_until": 0 }
/// { "object": "list", "total_usage": 1234.5 }
/// ```
///
/// ## Two figures, and neither means what its name says
///
/// **`hard_limit_usd` is not a limit.** New API computes it as
/// `remaining + used` (`controller/billing.go`), everything the key has ever
/// had. **`total_usage` is in hundredths**, as OpenAI's route reported cents.
/// So Pulse reads:
///
/// ```
/// remaining = hard_limit_usd − total_usage / 100
/// ```
///
/// Both sides are New API's own numbers, so this is arithmetic, not inference.
///
/// ## And no percentage is drawn from them
///
/// `used / (remaining + used)` depends on a **server** setting,
/// `DisplayTokenStatEnabled`, absent from the reply:
///
/// - **on**: the figures are the key's own and the fraction would be right.
/// - **off**: the figures are the *account's* and `used` is lifetime; someone
///   who spent $900 over a year and just topped up $100 would show 90% spent
///   with a full wallet.
///
/// Two meanings, no way to tell them apart. So this reports the money and no
/// fraction, as a sub2api wallet does; any ring is `BalanceRing`'s, applied in
/// `UsageStore`. [Docs/providers/newapi.md](../../../Docs/providers/newapi.md)
///
/// ## The unit is not in the reply either
///
/// The `_usd` in the field names is wrong on most deployments: New API
/// converts into the operator's display type and keeps the OpenAI name (a CNY
/// site reports yuan, a TOKENS site a token count). The public, keyless
/// `GET /api/status` carries `quota_display_type`; a site whose unit is not a
/// currency reports **no money at all**, not tokens wearing a dollar sign.
struct NewAPIUsageService: Sendable {
    let enteredKey: String?
    let address: String?
    /// The first account, or one added in Settings with its own address and
    /// key (`Provider.addsAccountsByAddress`). Every reading, failures
    /// included, carries it, so it is never filed under the first one's ring.
    var account = AccountKey(.newAPI)

    /// What New API substitutes for the amount under `UnlimitedQuota`: a
    /// literal in `controller/billing.go`, not a flag, so recognised by value.
    static let unlimitedSentinel: Double = 100_000_000

    /// People paste the root or the client config's base URL, which ends in `/v1`.
    private static let typedSuffixes = ["/v1"]

    /// Stamped with deployment and key so another server's cached reading never
    /// stands in for this one's failure (`ProviderUsage.requiresScopeMatch`).
    /// Moving deployments used to leave the old balance on the ring, stale, for
    /// up to a day whenever the new one refused.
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
        guard
            let subscriptionURL = Self.url(from: typed, path: "/v1/dashboard/billing/subscription"),
            let usageURL = Self.url(from: typed, path: "/v1/dashboard/billing/usage"),
            let statusURL = Self.url(from: typed, path: "/api/status")
        else {
            return .unavailable(account, reason: .serverAddressRefused)
        }

        async let subscriptionReply = Self.get(Subscription.self, from: subscriptionURL, key: key)
        async let usageReply = Self.get(Usage.self, from: usageURL, key: key)
        // **No key**: public site configuration, not account-scoped.
        async let statusReply = Self.get(Status.self, from: statusURL, key: nil)

        let (subscription, usage, status) = await (subscriptionReply, usageReply, statusReply)

        guard case .reply(let subscription) = subscription else {
            return .unavailable(account, reason: subscription.failure ?? .unreadableReply)
        }
        // No ceiling: a complete answer, and `remaining` against the sentinel
        // would be a hundred million of something.
        if Self.isUnlimited(subscription) {
            return .unavailable(account, reason: .noLimitsReported)
        }
        guard case .reply(let usage) = usage else {
            return .unavailable(account, reason: usage.failure ?? .unreadableReply)
        }

        // An unanswered status route leaves the unit unknown: report no money
        // rather than guess dollars.
        guard
            let remaining = Self.remaining(subscription: subscription, usage: usage),
            let currency = Self.currency(of: status.reply)
        else {
            return .unavailable(account, reason: .noLimitsReported)
        }

        let wallet = ProviderUsage.CreditAmount(amount: remaining, currency: currency)
        return ProviderUsage(
            account: account,
            // **None, ever**; see the note above.
            windows: [],
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: status.reply?.data?.systemName.flatMap { $0.isEmpty ? nil : $0 },
            creditBalance: Self.money(wallet),
            creditRemaining: wallet
        )
    }

    /// Shared with the other self-hosted gateway. See `GatewayAddress`.
    static func url(from typed: String, path: String) -> URL? {
        GatewayAddress.url(from: typed, path: path, trimming: typedSuffixes)
    }

    /// Not `Result`: `Unavailability` is a thing to display, not an `Error`.
    enum Fetched<Reply: Sendable>: Sendable {
        case reply(Reply)
        case failed(ProviderUsage.Unavailability)

        var reply: Reply? {
            if case .reply(let reply) = self { return reply }
            return nil
        }

        var failure: ProviderUsage.Unavailability? {
            if case .failed(let reason) = self { return reason }
            return nil
        }
    }

    private static func get<Reply: Decodable & Sendable>(
        _ type: Reply.Type, from url: URL, key: String?
    ) async -> Fetched<Reply> {
        var request = URLRequest(url: url)
        if let key { request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization") }
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request) else {
            return .failed(.unreachable)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .failed(.apiKeyRefused)
        case 429: return .failed(.rateLimited)
        default: return .failed(.serverError)
        }

        guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
            return .failed(.unreadableReply)
        }
        return .reply(reply)
    }

    struct Subscription: Decodable {
        /// `remaining + used`, in the site's display unit. **Not a ceiling.**
        let hardLimitUSD: Double?
        let softLimitUSD: Double?
        let systemHardLimitUSD: Double?
        let accessUntil: Double?

        enum CodingKeys: String, CodingKey {
            case hardLimitUSD = "hard_limit_usd"
            case softLimitUSD = "soft_limit_usd"
            case systemHardLimitUSD = "system_hard_limit_usd"
            case accessUntil = "access_until"
        }
    }

    struct Usage: Decodable {
        /// In **hundredths** of the display unit.
        let totalUsage: Double?

        enum CodingKeys: String, CodingKey {
            case totalUsage = "total_usage"
        }
    }

    struct Status: Decodable {
        struct Payload: Decodable {
            let quotaDisplayType: String?
            /// Older builds and one-api forks: only whether the figures are money.
            let displayInCurrency: Bool?
            let systemName: String?

            enum CodingKeys: String, CodingKey {
                case quotaDisplayType = "quota_display_type"
                case displayInCurrency = "display_in_currency"
                case systemName = "system_name"
            }
        }

        let success: Bool?
        let data: Payload?
    }

    /// **Hundredths, not units**: reading `total_usage` as units makes a wallet
    /// look a hundred times emptier, i.e. a notification announcing it spent.
    static func remaining(subscription: Subscription, usage: Usage) -> Double? {
        guard
            let total = subscription.hardLimitUSD, total.isFinite,
            let used = usage.totalUsage, used.isFinite
        else { return nil }
        return total - used / 100
    }

    /// The sentinel is a literal hundred million. All three fields are written
    /// from one variable, so agreement across them separates it from a
    /// deployment that genuinely sold exactly that much.
    static func isUnlimited(_ subscription: Subscription) -> Bool {
        [subscription.hardLimitUSD, subscription.softLimitUSD, subscription.systemHardLimitUSD]
            .allSatisfy { $0 == unlimitedSentinel }
    }

    /// **Nil rather than a default**: the `_usd` field names are not evidence
    /// (see the type note). The older `display_in_currency` is read only when
    /// the newer field is absent; it can only answer USD, which is what the
    /// builds that carried it assumed.
    static func currency(of status: Status?) -> String? {
        guard let payload = status?.data else { return nil }

        if let type = payload.quotaDisplayType?.trimmingCharacters(in: .whitespaces).uppercased(),
           !type.isEmpty {
            switch type {
            case "USD": return "USD"
            case "CNY": return "CNY"
            // Tokens, custom units and unrecognised new types are not currencies;
            // never quietly priced in dollars.
            default: return nil
            }
        }

        guard let inCurrency = payload.displayInCurrency else { return nil }
        return inCurrency ? "USD" : nil
    }

    static func money(_ wallet: ProviderUsage.CreditAmount) -> String {
        wallet.amount.formatted(Money.reportedStyle(wallet.currency))
    }

    static func storedKey() -> String? { APIKeyStore.key(for: .newAPI) }
}
