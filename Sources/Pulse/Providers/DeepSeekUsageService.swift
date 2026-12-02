// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// DeepSeek's prepaid balance.
///
/// One documented route, `GET https://api.deepseek.com/user/balance`, reached
/// with a key the user pastes into Settings and kept encrypted on this Mac.
/// Unlike most of this directory it is not an undocumented account endpoint
/// borrowed from a product's own UI — it is in DeepSeek's published API
/// reference, alongside chat completions.
///
/// ```json
/// { "is_available": true,
///   "balance_infos": [ { "currency": "CNY", "total_balance": "110.00",
///                        "granted_balance": "10.00",
///                        "topped_up_balance": "100.00" } ] }
/// ```
///
/// **There is no allowance, no window, no reset and no spend history** — not in
/// this reply and not anywhere else in the API (the usage history comes from
/// the web console, with its own sign-in — `DeepSeekConsole`). Every other provider Pulse
/// carries reports at least one percentage; this one reports money and stops.
/// So the denominator behind the ring has to come from somewhere, and
/// `BalanceBasis` is the enumeration of the only three places it can:
/// something Pulse watched, nothing at all, or a figure the user typed. Which
/// is in force is the user's choice and is stated on the card either way.
///
/// Every figure arrives as a **string**, including the money, and is parsed
/// here so nothing downstream has to know that.
struct DeepSeekUsageService: Sendable {
    let enteredKey: String?
    /// Which denominator to use. The user's choice, defaulting to the measured
    /// one.
    let basis: BalanceBasis
    /// What the user calls a full tank, for `.budget`. Nil, zero or negative
    /// leaves that mode with no denominator, which draws the balance alone
    /// rather than a fraction of a number nobody gave.
    let budget: Double?
    /// Which currency the ring follows when the account holds more than one.
    /// Nil takes the first the reply lists that has any money in it.
    let currency: String?
    /// The web console's sign-in, kept beside the key (`DeepSeekConsole`).
    /// It answers the balance when there is no key, or the key route fails —
    /// never instead of a key that works.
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
            // The console sign-in is the only credential, and it has lapsed:
            // say so, rather than asking for a key nobody needs.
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
        // The console stands in only for a key route that did not answer.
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
        /// No console token kept, or the console did not answer — the key
        /// route's own reason is the one worth showing then.
        case none
    }

    /// The balance out of the console's wallets, renewing a refused sign-in
    /// from the browser once.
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

        // The mark is advanced on every reading, whichever basis is in force:
        // switching to "since top-up" later should find a peak already there
        // rather than start over from whatever the balance happens to be that
        // afternoon.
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

    // MARK: - Reading the reply

    struct Reply: Decodable {
        struct Info: Decodable {
            let currency: String?
            /// Granted plus topped up. Money, as a string.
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

        /// DeepSeek's own word for whether this account can still make calls.
        let isAvailable: Bool?
        let balanceInfos: [Info]?

        enum CodingKeys: String, CodingKey {
            case isAvailable = "is_available"
            case balanceInfos = "balance_infos"
        }
    }

    /// One currency's money, with the strings turned into numbers.
    struct Purse: Equatable, Sendable {
        let currency: String
        let total: Double
        let granted: Double?
        let toppedUp: Double?
    }

    /// Which currency the ring follows.
    ///
    /// **The reply is an array**, and an account can hold both CNY and USD.
    /// They cannot be added together and Pulse will not pick a "main" one by
    /// comparing figures across currencies — ¥100 against $10 is not a
    /// comparison. So: the user's choice if they made one, else the first
    /// entry with money in it, else the first entry at all. The card lists
    /// every currency regardless of which one the ring follows.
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

    /// Money arrives as a string. A field that is absent or unparseable is
    /// **absent**, not zero — the same rule the other services learned the hard
    /// way, because a balance read as zero is a full red ring and a
    /// notification saying the account is spent.
    static func money(_ text: String?) -> Double? {
        guard let text else { return nil }
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return nil }
        return Double(trimmed)
    }

    // MARK: - Mapping

    /// At most one window, because there is at most one denominator.
    ///
    /// `.balanceOnly` produces none at all and the rail shows the money in
    /// place of a percentage. The other two produce a single `.spend` row whose
    /// `scope` names where its denominator came from, because that is the whole
    /// question a reader has about it.
    ///
    /// **No length and no reset**, ever. Prepaid credit does not turn over, so
    /// `reportsLength` is false and the seconds exist only to sort the row.
    static func windows(
        purse: Purse,
        basis: BalanceBasis,
        budget: Double?,
        peak: Double,
        since: Date,
        isAvailable: Bool?
    ) -> [UsageWindow] {
        // The rule is every API account's now; DeepSeek's own word on
        // whether it can still pay for a call is what marks it spent.
        BalanceRing.window(
            balance: purse.total, basis: basis, budget: budget, peak: peak,
            isExhausted: isAvailable == false
        ).map { [$0] } ?? []
    }

    /// What is left, in the currency the account is priced in.
    static func balance(_ purse: Purse) -> String {
        purse.total.formatted(Money.reportedStyle(purse.currency))
    }

    static func storedKey() -> String? { APIKeyStore.key(for: .deepSeek) }
}
