// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Tripo, the 3D generation API: the account's credits, and those held for
/// tasks still running.
///
/// Read with an API key the user pastes, from Tripo's documented balance
/// route, `GET https://openapi.tripo3d.ai/v3/account/balance`, which answers
/// `{ code: 0, data: { balance, frozen } }`. `balance` is what can still be
/// spent; `frozen` is held for tasks in progress and is not taken off it
/// again. Both are credits. From 1 December 2026 Tripo's console shows
/// dollars beside them at a stated rate, but the API keeps answering in
/// credits, and Pulse shows what the API says — never a currency.
///
/// There is no allowance and no period, so there is no ring: credits are not
/// money, and `BalanceRing` is only for money. The shape is the one Tripo's
/// API reference documents, cross-checked with CodexBar's plugin; no live
/// account has been read.
extension ProviderProfile {
    static let tripo = ProviderProfile(
        displayName: "Tripo",
        billing: .api,
        iconResource: "tripo",
        brandColour: 0xF8CF00,
        credential: .apiKey(optional: false),
        accessDescription: { .localized("Uses only the API key you enter in Settings. No Keychain prompt.") },
        keySubtitle: { .localized("From the API Keys page of the Tripo console. Stored encrypted on this Mac.") },
        spendingIsWatchedLocally: false,
        setupSlug: "tripo",
        fetch: { await TripoUsageService.fetch($0) }
    )
}

enum TripoUsageService {
    static let endpoint = URL(string: "https://openapi.tripo3d.ai/v3/account/balance")!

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

    /// A failure carries a non-zero `code` with `status: "error"` and a
    /// message, which is not shown.
    private struct Reply: Decodable {
        struct Balance: Decodable {
            let balance: Double?
            let frozen: Double?
        }

        let code: Int?
        let data: Balance?
    }

    static func reading(from data: Data, context: ProfileContext, now: Date = Date()) -> ProviderUsage {
        guard let reply = try? JSONDecoder().decode(Reply.self, from: data), let code = reply.code
        else { return context.unavailable(.unreadableReply) }
        guard code == 0 else { return context.unavailable(.serverError) }
        guard let balance = reply.data?.balance, balance.isFinite, balance >= 0
        else { return context.unavailable(.unreadableReply) }
        // Held credits are only mentioned when there are some to mention.
        let frozen = reply.data?.frozen.flatMap { $0.isFinite && $0 > 0 ? $0 : nil }
        return context.reading([], creditBalance: text(balance, reserved: frozen), at: now)
    }

    /// "9,800 credits", or "9,800 credits, 200 reserved".
    static func text(_ balance: Double, reserved: Double?) -> String {
        let credits = number(balance)
        guard let reserved else { return .localized("\(credits) credits") }
        return .localized("\(credits) credits, \(number(reserved)) reserved")
    }

    /// Up to two places, which is as fine as Tripo writes them.
    private static func number(_ value: Double) -> String {
        let formatter = NumberFormatter()
        formatter.numberStyle = .decimal
        formatter.maximumFractionDigits = 2
        formatter.locale = LocalizationSource.locale
        return formatter.string(from: NSNumber(value: value)) ?? String(value)
    }
}
