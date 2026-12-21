// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Cursor's limits, read from the account with the login the editor already
/// stored — see `CursorAppLogin` for how a cookie is made out of it.
///
/// Cursor bills a **month**, and the plan includes **two pools** as the
/// account page draws it: one for Cursor's own models (Composer, Cursor Grok)
/// and one for everything else. Spending past the first eats into the second,
/// then into agreed extra spend: three limits, three windows, all resetting
/// with the billing cycle.
///
/// **Unless the plan's included usage is weekly.** Newer plans (Premium among
/// them) include usage by the **week**, which the usage summary does not see:
/// it reports both monthly pools at 0% while Cursor's page says a quarter of
/// the week is gone (#87). The editor draws that week from `GetPlanInfo` (period
/// and reset) and `GetCurrentPeriodUsage` (figure), and so does this, through
/// the dashboard's REST form of each: one weekly window replaces the two pools.
///
/// Grok Bot is on this account but **not** read here (a weekly included
/// allowance, its own ring); it borrows this login. See `GrokBotUsageService`.
///
/// `GET cursor.com/api/usage-summary` is not public API and can change.
struct CursorUsageService: Sendable {
    private static let endpoint = URL(string: "https://cursor.com/api/usage-summary")!
    private static let planInfoEndpoint = URL(string: "https://cursor.com/api/dashboard/get-plan-info")!
    private static let periodUsageEndpoint =
        URL(string: "https://cursor.com/api/dashboard/get-current-period-usage")!

    func fetch(login: CursorAppLogin.Load? = nil) async -> ProviderUsage {
        let session: CursorAppLogin.Session
        switch login ?? CursorAppLogin.load() {
        case .token(let token):
            // A stored but spent token is a stale login, not an absent one.
            guard let built = CursorAppLogin.session(from: token) else {
                return .unavailable(.cursor, reason: .cursorLoginExpired)
            }
            session = built
        case .keychainRefused:
            return .unavailable(.cursor, reason: .cursorKeyRefused)
        // Unreadable even afresh; opening Cursor rewrites it.
        case .unreadable:
            return .unavailable(.cursor, reason: .cursorLoginExpired)
        case .absent:
            return .unavailable(.cursor, reason: .cursorSignInRequired)
        }

        // `URLSession` carries a `Cookie` header across a redirect to another
        // host (unlike `Authorization`), so redirects are refused.
        let configuration = NetworkSession.configured(.ephemeral)
        configuration.httpShouldSetCookies = false
        configuration.httpCookieStorage = nil
        configuration.urlCache = nil
        let http = URLSession(configuration: configuration, delegate: NoRedirects(), delegateQueue: nil)
        defer { http.invalidateAndCancel() }

        let reply: Reply
        switch await Self.read(Reply.self, from: Self.request(Self.endpoint, session: session), with: http) {
        case .success(let read): reply = read
        case .failure(let refusal): return .unavailable(.cursor, reason: refusal.reason)
        }

        var windows = Self.windows(from: reply)

        // Weekly plan: the monthly pools give way to the week. A failed
        // plan-info call says nothing, so the summary stands; once the plan
        // *has* said weekly, an unreadable week is a failed read, since the
        // pools would be a confident 0% of the wrong thing.
        if case .success(let planInfo) = await Self.read(
            PlanInfoReply.self, from: Self.post(Self.planInfoEndpoint, session: session), with: http
        ), let plan = planInfo.planInfo, plan.isWeekly {
            let usage: PeriodUsageReply
            switch await Self.read(
                PeriodUsageReply.self, from: Self.post(Self.periodUsageEndpoint, session: session), with: http
            ) {
            case .success(let read): usage = read
            case .failure(let refusal): return .unavailable(.cursor, reason: refusal.reason)
            }
            windows = Self.weeklyWindows(plan: plan, usage: usage, summary: windows)
        }

        guard !windows.isEmpty else {
            return .unavailable(.cursor, reason: .noLimitsReported)
        }

        return ProviderUsage(
            account: AccountKey(.cursor),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: Self.planName(reply.membershipType),
            creditBalance: Self.remaining(reply)
        )
    }

    private static func request(_ url: URL, session: CursorAppLogin.Session) -> URLRequest {
        var request = URLRequest(url: url)
        request.setValue(session.cookie, forHTTPHeaderField: "Cookie")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15
        return request
    }

    /// `POST {}` with the dashboard's own origin, as Grok Bot's status is read.
    private static func post(_ url: URL, session: CursorAppLogin.Session) -> URLRequest {
        var request = request(url, session: session)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("https://cursor.com", forHTTPHeaderField: "Origin")
        request.httpBody = Data("{}".utf8)
        return request
    }

    private struct Refusal: Error {
        let reason: ProviderUsage.Unavailability
    }

    private static func read<Value: Decodable>(
        _ type: Value.Type,
        from request: URLRequest,
        with http: URLSession
    ) async -> Result<Value, Refusal> {
        guard let (data, response) = try? await http.recordedData(for: request) else {
            return .failure(Refusal(reason: .unreachable))
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        // A parseable token with months left was refused: the login went bad,
        // so the remedy is to open Cursor, not to sign in.
        case 401, 403: return .failure(Refusal(reason: .cursorLoginExpired))
        case 429: return .failure(Refusal(reason: .rateLimited))
        default: return .failure(Refusal(reason: .serverError))
        }

        guard let value = try? JSONDecoder().decode(Value.self, from: data) else {
            return .failure(Refusal(reason: .unreadableReply))
        }
        return .success(value)
    }

    /// Internal so a fixture test can hold a reconstructed reply against this
    /// and the mapping functions below; do not tidy back to `private`.
    struct Reply: Decodable {
        /// `used`, `limit` and `remaining` are **cents**; lane percentages are percentages.
        struct Allowance: Decodable {
            let enabled: Bool?
            let used: Double?
            let limit: Double?
            let remaining: Double?
            /// The page's "Grok Build Models" (formerly "Cursor Models").
            let autoPercentUsed: Double?
            /// The page's "Other Models".
            let apiPercentUsed: Double?
        }

        struct Individual: Decodable {
            let plan: Allowance?
            let onDemand: Allowance?
            /// Enterprise plans: one shared allowance instead of two pools; cents.
            let overall: Allowance?
        }

        struct Team: Decodable {
            let pooled: Allowance?
            let onDemand: Allowance?
        }

        /// With `billingCycleEnd` it gives the real length (`cycleSeconds`).
        let billingCycleStart: String?
        let billingCycleEnd: String?
        let membershipType: String?
        let individualUsage: Individual?
        let teamUsage: Team?
    }

    /// `get-plan-info`, the REST form of `aiserver.v1.DashboardService/GetPlanInfo`.
    /// 64-bit stamps are milliseconds and may be strings (protobuf JSON); the
    /// period enum may come as name or number.
    struct PlanInfoReply: Decodable {
        struct PlanInfo: Decodable {
            let includedUsagePeriod: Period?
            let includedUsageResetsAt: Stamp?

            var isWeekly: Bool { includedUsagePeriod?.isWeekly == true }
        }

        let planInfo: PlanInfo?
    }

    /// `INCLUDED_USAGE_PERIOD_WEEKLY` or `2`. Anything else is not weekly and
    /// the pools stand.
    struct Period: Decodable {
        let isWeekly: Bool

        init(from decoder: Decoder) throws {
            let container = try decoder.singleValueContainer()
            if let number = try? container.decode(Int.self) {
                isWeekly = number == 2
            } else {
                let name = try container.decode(String.self).uppercased()
                isWeekly = name == "INCLUDED_USAGE_PERIOD_WEEKLY" || name == "WEEKLY"
            }
        }
    }

    /// **Milliseconds**, number or string. Unreadable is nil, never the epoch.
    struct Stamp: Decodable {
        let date: Date?

        init(from decoder: Decoder) throws {
            let container = try decoder.singleValueContainer()
            let milliseconds: Double? = if let number = try? container.decode(Double.self) {
                number
            } else if let text = try? container.decode(String.self) {
                Double(text.trimmingCharacters(in: .whitespaces))
            } else {
                nil
            }
            date = milliseconds.flatMap { $0.isFinite && $0 > 0 ? Date(timeIntervalSince1970: $0 / 1000) : nil }
        }
    }

    /// The REST form of `GetCurrentPeriodUsage`; only the weekly figure is read.
    struct PeriodUsageReply: Decodable {
        struct PlanUsage: Decodable {
            let totalPercentUsed: Double?
        }

        let planUsage: PlanUsage?
    }

    /// The figure is `totalPercentUsed` (what the editor draws under "Weekly
    /// usage limit") with `includedUsageResetsAt` as reset; the plan states the
    /// period, so seven days is a stated length. **No figure is no window**,
    /// not a week at 0%. Extra spend stays as it was.
    static func weeklyWindows(
        plan: PlanInfoReply.PlanInfo,
        usage: PeriodUsageReply,
        summary: [UsageWindow]
    ) -> [UsageWindow] {
        var found: [UsageWindow] = []
        if let percent = usage.planUsage?.totalPercentUsed, percent.isFinite {
            found.append(UsageWindow(
                id: "weekly",
                kind: .weekly,
                scope: nil,
                usedFraction: min(max(percent / 100, 0), 1),
                windowSeconds: 7 * 86_400,
                resetsAt: plan.includedUsageResetsAt?.date,
                isExhausted: percent >= 100
            ))
        }
        return found + summary.filter { $0.kind == .spend }
    }

    static func windows(from reply: Reply) -> [UsageWindow] {
        let resets = reply.billingCycleEnd.flatMap(Self.date(from:))
        let length = cycleSeconds(
            from: reply.billingCycleStart.flatMap(Self.date(from:)),
            to: resets
        )
        let plan = reply.individualUsage?.plan ?? reply.teamUsage?.pooled
        let overall = reply.individualUsage?.overall
        var found: [UsageWindow] = []

        // In the account page's order and names.
        if let pool = pool(plan?.autoPercentUsed, id: "cursorModels", scope: "Grok Build Models",
                           resets: resets, length: length) {
            found.append(pool)
        }
        if let pool = pool(plan?.apiPercentUsed, id: "otherModels", scope: "Other Models",
                           resets: resets, length: length) {
            found.append(pool)
        }

        // Fallback for an account reporting no pools. With pools this is a
        // different denominator and would read as a third, contradictory
        // limit; see `money(_:)`.
        if found.isEmpty, let window = money(plan ?? overall, id: "plan", kind: .monthly,
                                             resets: resets, length: length) {
            found.append(window)
        }

        // Extra spend, omitted unless the account turned it on ("0% of nothing"
        // says less than no row).
        if let window = money(
            reply.individualUsage?.onDemand ?? reply.teamUsage?.onDemand,
            id: "onDemand",
            kind: .spend,
            resets: resets,
            length: length
        ) {
            found.append(window)
        }

        return found
    }

    /// Nil unless the summary states **both** ends (#111): a cycle runs 28 to
    /// 31 days. Otherwise windows keep a flat thirty days as a sort key.
    static func cycleSeconds(from start: Date?, to end: Date?) -> Int? {
        guard let start, let end else { return nil }
        let seconds = end.timeIntervalSince(start)
        guard seconds.isFinite, seconds >= 1 else { return nil }
        return Int(seconds.rounded())
    }

    /// **The figure is a percentage, not a fraction**: 0.0267 means 0.0267%,
    /// and reading it as a fraction overstates a hundredfold. Settled by
    /// arithmetic: on an account 12¢ in, the three percentages imply pools of
    /// $450 and $22.50 and a combined $472.50 matching `totalPercentUsed` to
    /// the cent.
    ///
    /// Cursor's page shows **1%** for anything above zero, so a pool read as
    /// 0.03% (rounded to 0% here) shows 1% there; only the rounding differs.
    private static func pool(
        _ percent: Double?,
        id: String,
        scope: String,
        resets: Date?,
        length: Int?
    ) -> UsageWindow? {
        guard let percent else { return nil }

        return UsageWindow(
            id: id,
            kind: .monthly,
            scope: scope,
            usedFraction: min(max(percent / 100, 0), 1),
            // Stated length when both ends are given, otherwise a thirty-day
            // sort key.
            windowSeconds: length ?? 30 * 86_400,
            resetsAt: resets,
            reportsLength: length != nil,
            isExhausted: percent >= 100
        )
    }

    /// A **different denominator** from the two pools: the plan's cash value
    /// ($20 on Pro, whose pools are worth $472.50), so the two must never sit
    /// side by side. It is the extra-spend limit and the fallback when an
    /// account reports no pools.
    private static func money(
        _ allowance: Reply.Allowance?,
        id: String,
        kind: UsageWindow.Kind,
        resets: Date?,
        length: Int?
    ) -> UsageWindow? {
        guard
            let allowance,
            allowance.enabled != false,
            let used = allowance.used,
            let limit = allowance.limit,
            limit > 0
        else { return nil }

        return UsageWindow(
            id: id,
            kind: kind,
            scope: nil,
            usedFraction: min(max(used / limit, 0), 1),
            // The billing cycle, as for the pools.
            windowSeconds: length ?? 30 * 86_400,
            resetsAt: resets,
            reportsLength: length != nil,
            isExhausted: used >= limit,
            amounts: .init(
                used: used / 100,
                remaining: allowance.remaining.map { $0 / 100 },
                limit: limit / 100,
                currency: "USD"
            )
        )
    }

    /// A real balance, not an allowance, which is why it is reported here and
    /// not for Antigravity.
    static func remaining(_ reply: Reply) -> String? {
        guard
            let allowance = reply.individualUsage?.plan ?? reply.teamUsage?.pooled
                ?? reply.individualUsage?.overall,
            let remaining = allowance.remaining
        else { return nil }

        // Cents; Cursor prices in dollars, so a fixed code, not the locale's.
        return (remaining / 100).formatted(Money.reportedStyle("USD"))
    }

    /// "pro_plus" → "Pro+". Unfamiliar tiers are tidied and passed through.
    static func planName(_ membership: String?) -> String? {
        guard let membership, !membership.isEmpty else { return nil }

        return membership
            .split(separator: "_")
            .map { part -> String in
                part == "plus" ? "+" : part.prefix(1).uppercased() + part.dropFirst().lowercased()
            }
            .reduce(into: "") { name, part in
                name += (name.isEmpty || part == "+") ? part : " " + part
            }
    }

    /// Per call: `ISO8601DateFormatter` is not `Sendable`. Stamps carry milliseconds.
    private static func date(from text: String) -> Date? {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = formatter.date(from: text) { return date }

        formatter.formatOptions = [.withInternetDateTime]
        return formatter.date(from: text)
    }
}
