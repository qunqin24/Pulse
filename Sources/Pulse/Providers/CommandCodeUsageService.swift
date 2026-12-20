// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Command Code's plan limits, credit pool and org spend limits.
///
/// It bills a **credit balance in US dollars** rather than a token allowance,
/// with rolling usage windows and per-organisation spend limits on top.
///
/// The credential, in this order:
///
/// 1. **A key pasted into Settings**. It wins: a stale CLI login should not
///    override a deliberate choice (as for OpenCode Go).
/// 2. **What `cmd login` saved**, in `~/.commandcode/auth.json` (`apiKey`
///    beside `userId`, `userName`, `keyName`, `authenticatedAt`).
///
/// The CLI's `COMMAND_CODE_API_KEY` environment variable is deliberately **not**
/// read: Pulse is a launched app and does not inherit the shell environment.
///
/// ## The route
///
/// Four undocumented account routes on `https://api.commandcode.ai` with
/// `Authorization: Bearer <apiKey>`, the same four the CLI's `/usage` overlay
/// reads, in the same order:
///
/// - `GET /alpha/whoami?limits=1` — the organisation id the other three are
///   scoped by, and the org's spend limits.
/// - `GET /alpha/billing/credits` — the remaining credit, split into monthly,
///   purchased and free, plus the rolling window limits.
/// - `GET /alpha/billing/subscriptions` — the plan and the billing period.
/// - `GET /alpha/usage/summary?since=<period start>` — what has been spent
///   inside that period.
///
/// **What is not done:** the CLI carries a hard-coded table of monthly credit
/// allowances per plan id and prefers it as the denominator. Pulse does not
/// use it as if reported (see `CommandCodePlans`). The pool used here is what
/// the account said: credit still there plus money spent this period, the
/// CLI's own fallback.
struct CommandCodeUsageService: Sendable {
    let enteredKey: String?

    private static let host = "api.commandcode.ai"

    /// `.apiKey` takes only the pasted key, `.savedLogin` only `cmd login`'s.
    func fetch(source: UsageSource = .automatic) async -> ProviderUsage {
        let entered = enteredKey.flatMap { $0.isEmpty ? nil : $0 }
        let chosen: String? = switch source {
        case .apiKey: entered
        case .savedLogin: Self.storedKey()
        default: entered ?? Self.storedKey()
        }
        guard let key = chosen else {
            return .unavailable(.commandCode, reason: source == .savedLogin ? .localLoginMissing : .apiKeyMissing)
        }

        // `whoami` first and alone: it validates the key and its organisation
        // id scopes the other three. Failing here avoids three more requests
        // with a bad credential.
        let whoami: Whoami
        switch await Self.get(
            Whoami.self,
            path: "/alpha/whoami",
            items: [URLQueryItem(name: "limits", value: "1")],
            key: key
        ) {
        case .reply(let value): whoami = value
        case .failed(let reason): return .unavailable(.commandCode, reason: reason)
        }

        let org = whoami.org?.id
        async let creditsCall = Self.get(
            CreditsReply.self, path: "/alpha/billing/credits", items: Self.org(org), key: key
        )
        async let subscriptionCall = Self.get(
            SubscriptionReply.self, path: "/alpha/billing/subscriptions", items: Self.org(org), key: key
        )
        let (creditsFetch, subscriptionFetch) = await (creditsCall, subscriptionCall)

        // The credit pool is the reading; its failure is reported rather than
        // papered over with the windows that arrived.
        let credits: CreditsReply
        switch creditsFetch {
        case .reply(let value): credits = value
        case .failed(let reason): return .unavailable(.commandCode, reason: reason)
        }

        // No subscription is not a failure (pay-as-you-go is a complete
        // answer); the billing period just goes unstated.
        let subscription = subscriptionFetch.value

        // Passed through exactly as it arrived.
        var summaryItems = Self.org(org)
        if let since = subscription?.data?.currentPeriodStart?.query {
            summaryItems.append(URLQueryItem(name: "since", value: since))
        }
        let summary = await Self.get(
            SummaryReply.self, path: "/alpha/usage/summary", items: summaryItems, key: key
        ).value

        let reading = Reading(
            whoami: whoami, credits: credits, subscription: subscription, summary: summary
        )
        let windows = Self.windows(from: reading)
        guard !windows.isEmpty else {
            return .unavailable(.commandCode, reason: .noLimitsReported)
        }

        return ProviderUsage(
            account: AccountKey(.commandCode),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: Self.planName(subscription?.data?.planId ?? credits.credits?.planId),
            creditBalance: Self.balance(credits),
            creditRemaining: Self.remaining(credits)
        )
    }

    /// Only the production file: `auth.staging.json` and `auth.local.json` are
    /// not credentials for the service Pulse reports on.
    static func storedKey() -> String? {
        let url = URL(fileURLWithPath: ProviderInputs.current.home())
            .appending(path: ".commandcode/auth.json")

        guard
            let data = try? Data(contentsOf: url),
            let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let key = root["apiKey"] as? String,
            !key.isEmpty
        else { return nil }

        return key
    }

    private static func org(_ id: String?) -> [URLQueryItem] {
        id.map { [URLQueryItem(name: "orgId", value: $0)] } ?? []
    }

    /// Not `Result`: `Unavailability` is a description for the user, not an `Error`.
    private enum Fetched<Reply> {
        case reply(Reply)
        case failed(ProviderUsage.Unavailability)

        var value: Reply? {
            if case .reply(let value) = self { return value }
            return nil
        }
    }

    private static func get<Reply: Decodable>(
        _ type: Reply.Type,
        path: String,
        items: [URLQueryItem],
        key: String
    ) async -> Fetched<Reply> {
        var components = URLComponents()
        components.scheme = "https"
        components.host = host
        components.path = path
        if !items.isEmpty { components.queryItems = items }

        guard let url = components.url else { return .failed(.unreadableReply) }

        var request = URLRequest(url: url)
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request) else {
            return .failed(.unreachable)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        // Not `.signInRequired`: that message names Codex.
        case 401, 403: return .failed(.apiKeyRefused)
        case 429: return .failed(.rateLimited)
        default: return .failed(.serverError)
        }

        guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
            return .failed(.unreadableReply)
        }
        return .reply(reply)
    }

    struct Reading {
        let whoami: Whoami?
        let credits: CreditsReply?
        let subscription: SubscriptionReply?
        let summary: SummaryReply?
    }

    struct Whoami: Decodable {
        struct Org: Decodable {
            let id: String?
            let login: String?
        }

        /// `spent` and `limit` are US dollars; `exceeded` is the account's own verdict.
        struct SpendLimit: Decodable {
            /// `"model"` for one model; anything else is the organisation.
            let scope: String?
            let model: String?
            let modelLabel: String?
            let spent: Double?
            let limit: Double?
            let exceeded: Bool?
            let resetInterval: String?
            let resetAt: String?
        }

        let org: Org?
        let orgLimits: [SpendLimit]?
    }

    struct CreditsReply: Decodable {
        /// **What is left, not what is gone.** Three pots in US dollars.
        struct Credits: Decodable {
            let planId: String?
            let monthlyCredits: Double?
            let purchasedCredits: Double?
            let freeCredits: Double?
        }

        /// `used` and `cap` are dollars; `resetAt` is **epoch milliseconds**.
        struct Window: Decodable {
            let used: Double?
            let cap: Double?
            let resetAt: Double?
        }

        /// `limited` is the account's statement that these windows are in force;
        /// the CLI draws them only then, and so does Pulse.
        struct WindowLimits: Decodable {
            let limited: Bool?
            let fiveHour: Window?
            let weekly: Window?
        }

        let credits: Credits?
        let windowLimits: WindowLimits?
    }

    /// The one reply that nests its fields under `data`.
    struct SubscriptionReply: Decodable {
        struct Subscription: Decodable {
            let planId: String?
            let status: String?
            let currentPeriodStart: Stamp?
            let currentPeriodEnd: Stamp?
        }

        let data: Subscription?
    }

    struct SummaryReply: Decodable {
        let totalCost: Double?
        let totalCount: Double?
    }

    /// A period boundary the reply may spell as a date string or an epoch
    /// number (the CLI hands both to JavaScript's `Date`). The arrived text is
    /// kept so the period start goes back to the service verbatim.
    struct Stamp: Decodable, Equatable {
        let query: String
        let date: Date?

        init(from decoder: Decoder) throws {
            let container = try decoder.singleValueContainer()

            if let text = try? container.decode(String.self) {
                query = text
                date = CommandCodeUsageService.date(from: text)
                return
            }

            let number = try container.decode(Double.self)
            // Seconds vs milliseconds at 1e11, as in `VolcengineUsageService`:
            // 1e11 seconds is the year 5138, 1e11 ms is 1973.
            date = Date(timeIntervalSince1970: abs(number) > 100_000_000_000 ? number / 1_000 : number)
            // Kept so a whole number gains no decimal point. `Int64(_:)` traps,
            // so an out-of-range value stays a double.
            let whole = number == number.rounded() && abs(number) < 9e18
            query = whole ? String(Int64(number)) : String(number)
        }
    }

    /// Internal so the mapping can be driven against captured replies.
    ///
    /// Shortest window first. **Ties keep the order they were built in**:
    /// `sorted(by:)` is not stable and equal lengths are common here (weekly
    /// rolling beside weekly org limit, monthly org limit beside a 30-day
    /// period), so rows could swap between refreshes.
    static func windows(from reading: Reading) -> [UsageWindow] {
        let built = rollingWindows(reading.credits)
            + orgWindows(reading.whoami)
            + [creditWindow(reading)].compactMap { $0 }

        return built.enumerated()
            .sorted { ($0.element.windowSeconds, $0.offset) < ($1.element.windowSeconds, $1.offset) }
            .map(\.element)
    }

    /// `reportsLength` is true because the reply *names* the lengths
    /// (`fiveHour`, `weekly`). Whether either rolls rather than sitting on a
    /// fixed boundary is not established from a live account; if it does, this
    /// flag changes, as it did for Kimi's rolling week.
    private static func rollingWindows(_ reply: CreditsReply?) -> [UsageWindow] {
        guard let limits = reply?.windowLimits, limits.limited == true else { return [] }

        return [
            rolling(limits.fiveHour, id: "five-hour", kind: .fiveHour, seconds: 5 * 3_600),
            rolling(limits.weekly, id: "weekly", kind: .weekly, seconds: 7 * 86_400),
        ].compactMap { $0 }
    }

    private static func rolling(
        _ window: CreditsReply.Window?,
        id: String,
        kind: UsageWindow.Kind,
        seconds: Int
    ) -> UsageWindow? {
        guard
            let window,
            let cap = window.cap,
            cap > 0,
            let used = window.used
        else { return nil }

        return UsageWindow(
            id: id,
            kind: kind,
            scope: nil,
            usedFraction: min(max(used / cap, 0), 1),
            windowSeconds: seconds,
            // Milliseconds, not seconds.
            resetsAt: window.resetAt.map { Date(timeIntervalSince1970: $0 / 1_000) },
            isExhausted: used >= cap
        )
    }

    /// Money, already counted as **spent**; no inversion.
    ///
    /// **A ceiling of zero or less is not a denominator, so there is no row.**
    /// `-1` is the usual way to say *unlimited*; reading it as "reached" would
    /// paint an untouched organisation red and have `UsageAlerts` announce a
    /// limit the account never reported. `exceeded` stays the account's verdict.
    private static func orgWindows(_ whoami: Whoami?) -> [UsageWindow] {
        // Ids are built from what each limit *is*: a pin is resolved by id, and
        // positional ids would silently move a pin to another model. Position
        // is only the tie-break.
        var seen: [String: Int] = [:]

        return (whoami?.orgLimits ?? []).compactMap { limit -> UsageWindow? in
            guard let ceiling = limit.limit, ceiling > 0, let spent = limit.spent else { return nil }

            // The organisation as a whole is left unscoped: "Org-wide" adds
            // nothing to the heading.
            let named = (limit.modelLabel ?? limit.model)?
                .trimmingCharacters(in: .whitespaces)
            let scope = limit.scope == "model"
                ? named.flatMap { $0.isEmpty ? nil : $0 }
                : nil

            let (seconds, stated) = interval(limit.resetInterval)

            // Two limits alike in scope, model and period are indistinguishable
            // in the reply too; only those fall back to arrival order.
            let identity = [limit.scope ?? "org", limit.model, limit.resetInterval]
                .compactMap { $0 }
                .joined(separator: ".")
            let occurrence = seen[identity, default: 0]
            seen[identity] = occurrence + 1
            let id = occurrence == 0 ? "org.\(identity)" : "org.\(identity).\(occurrence)"

            return UsageWindow(
                id: id,
                kind: .spend,
                scope: scope,
                usedFraction: min(max(spent / ceiling, 0), 1),
                windowSeconds: seconds,
                resetsAt: limit.resetAt.flatMap(Self.date(from:)),
                reportsLength: stated,
                isExhausted: limit.exceeded == true
            )
        }
    }

    /// A reset interval as a length, and whether the provider **stated** it.
    /// A month is stored as a flat 30 days so it sorts after the others (as for
    /// Cursor and Copilot) and must not feed the window clock or the forecast.
    /// `total` is a lifetime cap; its seconds are only a sort key.
    private static func interval(_ name: String?) -> (seconds: Int, stated: Bool) {
        switch name {
        case "daily": (86_400, true)
        case "weekly": (7 * 86_400, true)
        case "monthly": (30 * 86_400, false)
        default: (365 * 86_400, false)
        }
    }

    /// The plan's grant while one is running, the purchased balance when none
    /// is. A plan's allowance resets each period and purchased credit does not,
    /// so adding the pots would draw a Pro subscriber with $200 of top-up who
    /// has burnt $28 of a $30 month at **12%**: silence, then a wall.
    private static func creditWindow(_ reading: Reading) -> UsageWindow? {
        guard let credits = reading.credits?.credits else { return nil }

        return isOnAPlan(reading) ? planWindow(reading, credits) : poolWindow(reading, credits)
    }

    /// The grant is not reported; see `CommandCodePlans` for that compromise.
    /// The remainder is, so only the denominator is inferred. The row carries
    /// `isEstimated` (a flag, not a `scope`, which `--json` promises is the
    /// same in every language).
    ///
    /// **A plan this build cannot size draws nothing**: falling through to the
    /// pool below would answer the wrong question.
    private static func planWindow(_ reading: Reading, _ credits: CreditsReply.Credits) -> UsageWindow? {
        guard
            let grant = CommandCodePlans.monthlyCredits(forPlan: planID(reading)),
            grant > 0,
            // Absent is not zero: without the remainder there is no numerator.
            let reported = credits.monthlyCredits
        else { return nil }

        let remaining = min(max(reported, 0), grant)
        let period = billingPeriod(reading)

        return UsageWindow(
            id: "monthly",
            kind: .monthly,
            scope: nil,
            usedFraction: (grant - remaining) / grant,
            windowSeconds: period.seconds ?? 30 * 86_400,
            resetsAt: period.end,
            reportsLength: period.seconds != nil,
            estimate: .planPrice,
            // Nothing left is spent whatever the percentage rounds to.
            isExhausted: reported <= 0
        )
    }

    /// What an account with no plan has bought, as a spend limit.
    ///
    /// **Both halves have to have been reported, and absent is not zero.** Left
    /// plus spent is the period's starting money; a missing half leaves no
    /// denominator, so no window (as `planWindow`).
    ///
    /// - Every credit pot absent (what a renamed field produces) would put the
    ///   whole pool in the numerator and draw a **full red ring with
    ///   `isExhausted`**, making `UsageAlerts` announce a limit the provider
    ///   never reported.
    /// - A failed summary call would put zero in the numerator and draw an
    ///   **untouched ring** for an account that may be at the wall.
    private static func poolWindow(_ reading: Reading, _ credits: CreditsReply.Credits) -> UsageWindow? {
        let pots = [credits.monthlyCredits, credits.purchasedCredits, credits.freeCredits]
        guard
            pots.contains(where: { $0 != nil }),
            let reportedSpend = reading.summary?.totalCost
        else { return nil }

        let remaining = pots.compactMap { $0 }.reduce(0) { $0 + max(0, $1) }
        let spent = max(0, reportedSpend)
        let pool = remaining + spent
        // Nothing left and nothing spent: no pool reported, not an empty one.
        guard pool > 0 else { return nil }

        let period = billingPeriod(reading)

        return UsageWindow(
            id: "credits",
            kind: .spend,
            scope: nil,
            usedFraction: min(max(spent / pool, 0), 1),
            windowSeconds: period.seconds ?? 30 * 86_400,
            resetsAt: period.end,
            reportsLength: period.seconds != nil,
            isExhausted: remaining <= 0
        )
    }

    /// A length only where the reply gave both ends; otherwise the month is a
    /// sort key and nothing divides by it.
    private static func billingPeriod(_ reading: Reading) -> (end: Date?, seconds: Int?) {
        let period = reading.subscription?.data
        let start = period?.currentPeriodStart?.date
        let end = period?.currentPeriodEnd?.date
        let seconds = start.flatMap { start in end.map { $0.timeIntervalSince(start) } }
            .flatMap { $0 > 0 ? Int($0) : nil }
        return (end, seconds)
    }

    /// `credits` carries its own `planId`, which survives the (allowed to
    /// fail) subscription lookup failing.
    static func planID(_ reading: Reading) -> String? {
        let id = reading.subscription?.data?.planId ?? reading.credits?.credits?.planId
        return id?.isEmpty == false ? id : nil
    }

    /// `"active"` is the CLI's own test; anything else (cancelled, past due,
    /// trialing, lapsed) is an account on what it bought, which can be measured
    /// from reported numbers alone.
    static func isOnAPlan(_ reading: Reading) -> Bool {
        // **No answer is not an answer of "none"**: the lookup may fail, and
        // reading that as no plan would show the pooled balance to a
        // subscriber. `credits.planId` names the plan then.
        guard let subscription = reading.subscription else {
            return planID(reading) != nil
        }

        // It answered: no subscription means on what it bought, whatever a
        // stale `planId` in the credits reply says.
        guard let plan = subscription.data else { return false }

        // No status means the shape has moved. Treat as running: the cost is a
        // row this build cannot size (drawn as nothing); the other way would
        // pass the pooled balance off as a plan.
        guard let status = plan.status else { return true }
        return status.lowercased() == "active"
    }

    /// `individual-pro` → "Individual Pro". Tidied, not mapped, so a tier added
    /// after this build still shows a name.
    static func planName(_ id: String?) -> String? {
        guard let id, !id.isEmpty else { return nil }

        return id
            .split(whereSeparator: { $0 == "-" || $0 == "_" })
            .map { $0.prefix(1).uppercased() + $0.dropFirst().lowercased() }
            .joined(separator: " ")
    }

    /// For the low-balance warning. Nil where no pot was reported.
    static func remaining(_ reply: CreditsReply?) -> ProviderUsage.CreditAmount? {
        guard let credits = reply?.credits else { return nil }

        let pots = [credits.monthlyCredits, credits.purchasedCredits, credits.freeCredits]
        guard pots.contains(where: { $0 != nil }) else { return nil }

        return .init(
            amount: pots.compactMap { $0 }.reduce(0) { $0 + max(0, $1) },
            // The reply never states the currency; it is US dollars.
            currency: "USD"
        )
    }

    /// Fixed USD rather than the reader's currency.
    static func balance(_ reply: CreditsReply?) -> String? {
        guard let credits = reply?.credits else { return nil }

        let amounts = [credits.monthlyCredits, credits.purchasedCredits, credits.freeCredits]
        guard amounts.contains(where: { $0 != nil }) else { return nil }

        return amounts.compactMap { $0 }.reduce(0) { $0 + max(0, $1) }
            .formatted(Money.reportedStyle("USD"))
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
