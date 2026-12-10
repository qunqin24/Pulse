// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// DeepSeek's prepaid balance.
///
/// One documented route, `GET https://api.deepseek.com/user/balance`, with a
/// pasted key; unlike most here it is in DeepSeek's published API reference.
///
/// ```json
/// { "is_available": true,
///   "balance_infos": [ { "currency": "CNY", "total_balance": "110.00",
///                        "granted_balance": "10.00",
///                        "topped_up_balance": "100.00" } ] }
/// ```
///
/// **There is no allowance, window, reset or spend history** in the API (usage
/// history comes from the web console, `DeepSeekConsole`). It reports money
/// and stops, so the ring's denominator comes from one of three places
/// (`BalanceBasis`): something Pulse watched, nothing, or a figure the user
/// typed, stated on the card either way.
///
/// Every figure arrives as a **string**, parsed here.
struct DeepSeekUsageService: Sendable {
    let enteredKey: String?
    let basis: BalanceBasis
    /// For `.budget`. Nil, zero or negative means no denominator: the balance
    /// alone.
    let budget: Double?
    let currency: String?
    /// Answers when there is no key or the key route fails, never instead of a
    /// working key (`DeepSeekConsole`).
    var consoleToken: String? = nil

    private static let endpoint = URL(string: "https://api.deepseek.com/user/balance")!

    /// `.apiKey` asks only with the key, `.browserSession` only the console;
    /// pinned, each failure is reported as itself.
    func fetch(source: UsageSource = .automatic) async -> ProviderUsage {
        if source == .browserSession {
            guard let token = consoleToken, !token.isEmpty else {
                return .unavailable(.deepSeek, reason: .sessionMissing)
            }
            switch await fromConsole() {
            case .read(let usage): return usage
            case .signedOut: return .unavailable(.deepSeek, reason: .sessionExpired)
            case .none: return .unavailable(.deepSeek, reason: .unreachable)
            }
        }
        guard let key = enteredKey.flatMap({ $0.isEmpty ? nil : $0 }) else {
            if source == .apiKey { return .unavailable(.deepSeek, reason: .apiKeyMissing) }
            switch await fromConsole() {
            case .read(let usage): return usage
            // The only credential has lapsed: say so, not ask for an unneeded key.
            case .signedOut: return .unavailable(.deepSeek, reason: .sessionExpired)
            case .none: return .unavailable(.deepSeek, reason: .apiKeyMissing)
            }
        }

        var request = URLRequest(url: Self.endpoint)
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15

        let keyed: ProviderUsage
        if let (data, response) = try? await NetworkSession.shared.recordedData(for: request) {
            keyed = reading(data: data, status: (response as? HTTPURLResponse)?.statusCode)
        } else {
            keyed = .unavailable(.deepSeek, reason: .unreachable)
        }
        if source == .automatic, case .unavailable(let reason) = keyed.state,
           [.apiKeyRefused, .unreachable, .serverError, .unreadableReply].contains(reason),
           case .read(let console) = await fromConsole() {
            return console
        }
        return keyed
    }

    private enum ConsoleBalance {
        case read(ProviderUsage)
        case signedOut
        case none
    }

    private func fromConsole() async -> ConsoleBalance {
        guard let token = consoleToken, !token.isEmpty else { return .none }
        switch await DeepSeekConsole.balanceRenewing(token: token) {
        case .success(let reply):
            var usage = reading(reply)
            guard case .live = usage.state else { return .none }
            usage.origin = .webSession
            return .read(usage)
        case .failure(.signedOut):
            return .signedOut
        case .failure(.failed):
            return .none
        }
    }

    private func reading(data: Data, status: Int?) -> ProviderUsage {
        switch status {
        case 200: break
        case 401, 403: return .unavailable(.deepSeek, reason: .apiKeyRefused)
        case 429: return .unavailable(.deepSeek, reason: .rateLimited)
        default: return .unavailable(.deepSeek, reason: .serverError)
        }

        guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
            return .unavailable(.deepSeek, reason: .unreadableReply)
        }
        return reading(reply)
    }

    private func reading(_ reply: Reply) -> ProviderUsage {
        guard let purse = Self.purse(from: reply, preferring: currency) else {
            return .unavailable(.deepSeek, reason: .noLimitsReported)
        }

        // Advanced on every reading whichever basis is in force, so switching
        // to "since top-up" finds a peak already there.
        var marks = DeepSeekBaseline.marks()
        let mark = DeepSeekBaseline.advanced(
            marks[purse.currency], seeing: purse.total, at: Date()
        )
        if marks[purse.currency] != mark {
            marks[purse.currency] = mark
            DeepSeekBaseline.store(marks)
        }

        return ProviderUsage(
            account: AccountKey(.deepSeek),
            windows: Self.windows(
                purse: purse, basis: basis, budget: budget, peak: mark.peak,
                since: mark.setAt, isAvailable: reply.isAvailable
            ),
            observedAt: Date(),
            state: .live,
            plan: nil,
            creditBalance: Self.balance(purse),
            creditRemaining: .init(amount: purse.total, currency: purse.currency)
        )
    }

    struct Reply: Decodable {
        struct Info: Decodable {
            let currency: String?
            let totalBalance: String?
            let grantedBalance: String?
            let toppedUpBalance: String?

            enum CodingKeys: String, CodingKey {
                case currency
                case totalBalance = "total_balance"
                case grantedBalance = "granted_balance"
                case toppedUpBalance = "topped_up_balance"
            }
        }

        let isAvailable: Bool?
        let balanceInfos: [Info]?

        enum CodingKeys: String, CodingKey {
            case isAvailable = "is_available"
            case balanceInfos = "balance_infos"
        }
    }

    struct Purse: Equatable, Sendable {
        let currency: String
        let total: Double
        let granted: Double?
        let toppedUp: Double?
    }

    /// An account can hold both CNY and USD, which cannot be added or compared
    /// (¥100 against $10). So: the user's choice, else the first entry with
    /// money, else the first. The card lists every currency regardless.
    static func purse(from reply: Reply, preferring currency: String?) -> Purse? {
        let purses = (reply.balanceInfos ?? []).compactMap(purse(from:))
        guard !purses.isEmpty else { return nil }

        if let currency, let chosen = purses.first(where: { $0.currency == currency }) {
            return chosen
        }
        return purses.first(where: { $0.total > 0 }) ?? purses.first
    }

    static func purse(from info: Reply.Info) -> Purse? {
        guard
            let currency = info.currency, !currency.isEmpty,
            let total = money(info.totalBalance)
        else { return nil }

        return Purse(
            currency: currency,
            total: total,
            granted: money(info.grantedBalance),
            toppedUp: money(info.toppedUpBalance)
        )
    }

    /// An absent or unparseable field is **absent**, not zero: zero is a full
    /// red ring and a notification saying the account is spent.
    static func money(_ text: String?) -> Double? {
        guard let text else { return nil }
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return nil }
        return Double(trimmed)
    }

    /// `.balanceOnly` produces none and the rail shows the money. The other two
    /// produce one `.spend` row whose `scope` names where its denominator came
    /// from. **No length and no reset**: prepaid credit does not turn over, so
    /// `reportsLength` is false and the seconds only sort the row.
    static func windows(
        purse: Purse,
        basis: BalanceBasis,
        budget: Double?,
        peak: Double,
        since: Date,
        isAvailable: Bool?
    ) -> [UsageWindow] {
        // DeepSeek's own word on whether it can still pay for a call marks it spent.
        BalanceRing.window(
            balance: purse.total, currency: purse.currency, basis: basis, budget: budget, peak: peak,
            isExhausted: isAvailable == false
        ).map { [$0] } ?? []
    }

    static func balance(_ purse: Purse) -> String {
        purse.total.formatted(Money.reportedStyle(purse.currency))
    }

    static func storedKey() -> String? { APIKeyStore.key(for: .deepSeek) }
}
