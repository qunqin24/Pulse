// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Meshy, the 3D generation API: the credits the account can still spend.
///
/// Read with an API key the user pastes, from Meshy's documented balance
/// route, `GET https://api.meshy.ai/openapi/v2/balance`, which answers
/// `{ balance, monthly_credits, permanent_credits, monthly_resets_at }`.
/// `balance` is what can be spent now: usually the monthly credits plus the
/// permanent ones, lower when a team or workspace credit limit applies to the
/// key's owner. Pulse shows `balance` and nothing else, so a capped member
/// never sees the pool's larger figure.
///
/// There is no allowance and no period to fill a ring with, and credits are
/// not money, so there is no ring: `BalanceRing` is only for money. The shape
/// is the one Meshy's API reference documents; the fixtures are synthetic.
extension ProviderProfile {
    static let meshy = ProviderProfile(
        displayName: "Meshy",
        billing: .api,
        iconResource: "meshy",
        brandColour: 0xC5F955,
        credential: .apiKey(optional: false),
        accessDescription: { .localized("Uses only the API key you enter in Settings. No Keychain prompt.") },
        keySubtitle: { .localized("From the API Keys page on meshy.ai. Stored encrypted on this Mac.") },
        spendingIsWatchedLocally: false,
        setupSlug: "meshy",
        fetch: { await MeshyUsageService.fetch($0) }
    )
}

enum MeshyUsageService {
    static let endpoint = URL(string: "https://api.meshy.ai/openapi/v2/balance")!

    static func fetch(_ context: ProfileContext, session: URLSession? = nil) async -> ProviderUsage {
        guard let key = context.trimmedCredential else { return context.unavailable(.apiKeyMissing) }
        switch await ProfileHTTP.data(for: ProfileHTTP.bearer(endpoint, token: key), session: session) {
        case .failure(let reason):
            return context.unavailable(reason)
        case .success(let data):
            return reading(from: data, context: context)
        }
    }

    /// The other fields (`monthly_credits`, `permanent_credits`,
    /// `monthly_resets_at`) describe the pool, not what this key may spend,
    /// so they are not read.
    private struct Reply: Decodable {
        let balance: Double?
    }

    static func reading(from data: Data, context: ProfileContext, now: Date = Date()) -> ProviderUsage {
        guard let reply = try? JSONDecoder().decode(Reply.self, from: data),
              let balance = reply.balance, balance.isFinite, balance >= 0
        else { return context.unavailable(.unreadableReply) }
        return context.reading([], creditBalance: text(balance), at: now)
    }

    /// "9,800 credits".
    static func text(_ balance: Double) -> String {
        let formatter = NumberFormatter()
        formatter.numberStyle = .decimal
        formatter.maximumFractionDigits = 0
        formatter.locale = LocalizationSource.locale
        let credits = formatter.string(from: NSNumber(value: balance)) ?? String(Int(balance))
        return .localized("\(credits) credits")
    }
}
