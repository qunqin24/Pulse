// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// SiliconFlow, the international platform (siliconflow.com): the prepaid
/// balance in US dollars.
///
/// Read with an API key the user pastes, from SiliconFlow's documented
/// "Retrieve user info" route, `GET https://api.siliconflow.com/v1/user/info`.
/// The balance is `totalBalance`, as reported, a negative one included: an
/// overdue account is shown as one. The platform states no allowance, so any
/// ring is the shared `BalanceRing`'s, never SiliconFlow's.
///
/// **Not the China platform (siliconflow.cn).** SiliconFlow retired the same
/// route on `api.siliconflow.cn` on 2026-08-14 and has announced no
/// replacement yet (its release notes), so a China key has nothing to read
/// the balance from. The China console's own wallet route answers only to a
/// browser session, which is read by a provider of its own,
/// `SiliconFlowChinaUsageService`.
///
/// The shape is the one SiliconFlow's API reference documents, cross-checked
/// with CodexBar's plugin; no live account has been read.
extension ProviderProfile {
    static let siliconFlow = ProviderProfile(
        displayName: "SiliconFlow",
        billing: .api,
        iconResource: "siliconcloud",
        brandColour: 0x6E29F5,
        credential: .apiKey(optional: false),
        accessDescription: { .localized("Uses only the API key you enter in Settings. No Keychain prompt.") },
        keySubtitle: { .localized("From cloud.siliconflow.com, the international console. Stored encrypted on this Mac.") },
        reportsSpendableBalance: true,
        spendingIsWatchedLocally: false,
        setupSlug: "siliconflow",
        fetch: { await SiliconFlowUsageService.fetch($0) }
    )
}

enum SiliconFlowUsageService {
    static let endpoint = URL(string: "https://api.siliconflow.com/v1/user/info")!
    /// What the international platform prices in. The reply names none.
    static let currency = "USD"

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

    /// `{ code, message, status, data: { balance, chargeBalance, totalBalance,
    /// status, … } }`. The money is written as strings; a number is read too.
    private struct Reply: Decodable {
        struct User: Decodable {
            let totalBalance: Amount?
        }

        let code: Int?
        let status: Bool?
        let data: User?
    }

    /// A figure written as `"88.88"` or as `88.88`. Anything else is nil —
    /// absent, never zero.
    private struct Amount: Decodable {
        let value: Double?

        init(from decoder: any Decoder) throws {
            let container = try decoder.singleValueContainer()
            if let number = try? container.decode(Double.self) {
                value = number
            } else if let text = try? container.decode(String.self) {
                value = Double(text.trimmingCharacters(in: .whitespaces))
            } else {
                value = nil
            }
        }
    }

    /// SiliconFlow's code for a token it does not accept, which it also sends
    /// with HTTP 401.
    private static let invalidToken = 30014
    private static let success = 20000

    static func reading(from data: Data, context: ProfileContext, now: Date = Date()) -> ProviderUsage {
        guard let reply = try? JSONDecoder().decode(Reply.self, from: data), let code = reply.code
        else { return context.unavailable(.unreadableReply) }
        if code == invalidToken { return context.unavailable(.apiKeyRefused) }
        guard code == success, reply.status == true else { return context.unavailable(.serverError) }
        guard let total = reply.data?.totalBalance?.value, total.isFinite
        else { return context.unavailable(.unreadableReply) }

        return context.reading(
            [],
            creditBalance: Money.reported(total, code: currency),
            creditRemaining: ProviderUsage.CreditAmount(amount: total, currency: currency),
            at: now
        )
    }
}
