// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// V2EX's AI Chat allowance, read with a Personal Access Token.
///
/// One documented route, `GET https://edge.v2ex.com/api/v2/chat/quota`, with a
/// published help page (`https://edge.v2ex.com/help/quota`) stating the rules.
///
/// ```json
/// { "success": true, "result": {
///     "active": false, "total_tokens": 8020000, "used_tokens": 0,
///     "remaining_tokens": 8020000, "used_percent": 0,
///     "period_start": 0, "period_end": 0,
///     "extra_usage": { "pack_count": 1, "total_tokens": 12000000,
///                      "used_tokens": 34897, "remaining_tokens": 11965103 } } }
/// ```
///
/// **The window does not run until it is used.** V2EX starts a five-hour
/// window on the next message, so `active: false` reports the allowance that
/// *would* be granted with `period_start` / `period_end` of zero: a complete
/// answer, drawn at nothing spent with no reset or length claimed. Asking this
/// route never starts a window.
///
/// The extra pack (`extra_usage`, 额外用量) has its own size, no expiry, no
/// window, and is spent after the five hours. It is `UsageWindow.Kind.topUp`,
/// not folded in: a spent window with a full pack is not out of quota.
struct V2EXUsageService: Sendable {
    let enteredKey: String?

    private static let endpoint = URL(string: "https://edge.v2ex.com/api/v2/chat/quota")!

    static let windowSeconds = 5 * 3_600

    func fetch() async -> ProviderUsage {
        guard let key = enteredKey.flatMap({ $0.isEmpty ? nil : $0 }) else {
            return .unavailable(.v2ex, reason: .apiKeyMissing)
        }

        var request = URLRequest(url: Self.endpoint)
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request) else {
            return .unavailable(.v2ex, reason: .unreachable)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .unavailable(.v2ex, reason: .apiKeyRefused)
        case 429: return .unavailable(.v2ex, reason: .rateLimited)
        default: return .unavailable(.v2ex, reason: .serverError)
        }

        guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
            return .unavailable(.v2ex, reason: .unreadableReply)
        }

        // 200 with a refusal in the body; scoped to the token, so only the token.
        guard reply.success != false, let quota = reply.result else {
            return .unavailable(.v2ex, reason: reply.success == false ? .apiKeyRefused : .unreadableReply)
        }

        let windows = Self.windows(from: quota)
        guard !windows.isEmpty else {
            return .unavailable(.v2ex, reason: .noLimitsReported)
        }

        return ProviderUsage(
            account: AccountKey(.v2ex),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: nil,
            creditBalance: nil,
            creditRemaining: nil
        )
    }

    struct Reply: Decodable {
        struct Quota: Decodable {
            /// False means no window has started, not out of quota.
            let active: Bool?
            let totalTokens: Double?
            let usedTokens: Double?
            let remainingTokens: Double?
            /// Zero when no window runs, so never a date without `active`.
            let periodStart: Double?
            let periodEnd: Double?
            let extraUsage: Extra?

            enum CodingKeys: String, CodingKey {
                case active
                case totalTokens = "total_tokens"
                case usedTokens = "used_tokens"
                case remainingTokens = "remaining_tokens"
                case periodStart = "period_start"
                case periodEnd = "period_end"
                case extraUsage = "extra_usage"
            }
        }

        /// The 加油包: bought on top, spent after the window's, no expiry.
        struct Extra: Decodable {
            let packCount: Int?
            let totalTokens: Double?
            let usedTokens: Double?
            let remainingTokens: Double?

            enum CodingKeys: String, CodingKey {
                case packCount = "pack_count"
                case totalTokens = "total_tokens"
                case usedTokens = "used_tokens"
                case remainingTokens = "remaining_tokens"
            }
        }

        let success: Bool?
        let result: Quota?
    }

    /// The fraction is `used_tokens` over `total_tokens`, not the whole-number
    /// `used_percent`, so the panel does not round a rounding.
    static func windows(from quota: Reply.Quota) -> [UsageWindow] {
        var windows: [UsageWindow] = []
        let isActive = quota.active ?? false

        if let fraction = self.fraction(used: quota.usedTokens, total: quota.totalTokens) {
            windows.append(UsageWindow(
                id: "window",
                kind: .fiveHour,
                scope: nil,
                usedFraction: fraction,
                windowSeconds: windowSeconds,
                // **Only while a window runs**: otherwise `period_end` is zero,
                // a 1970 countdown.
                resetsAt: isActive ? date(quota.periodEnd) : nil,
                // Real but not started: a length with no reset would draw an
                // elapsed arc for a clock that is not running.
                reportsLength: isActive,
                isExhausted: isSpent(quota.remainingTokens)
            ))
        }

        if let extra = quota.extraUsage, (extra.packCount ?? 0) > 0,
           let fraction = self.fraction(used: extra.usedTokens, total: extra.totalTokens) {
            windows.append(UsageWindow(
                id: "extra",
                kind: .topUp,
                scope: nil,
                usedFraction: fraction,
                // Sort key only: no expiry, so no length or countdown; last
                // because spent last.
                windowSeconds: 30 * 86_400,
                resetsAt: nil,
                reportsLength: false,
                isExhausted: isSpent(extra.remainingTokens)
            ))
        }

        return windows
    }

    /// A total of zero is not an allowance to divide by.
    static func fraction(used: Double?, total: Double?) -> Double? {
        guard
            let total, total.isFinite, total > 0,
            let used, used.isFinite
        else { return nil }
        return min(max(used / total, 0), 1)
    }

    /// V2EX's own remainder, not arithmetic: absent says nothing, and zero would
    /// mark an allowance spent on silence.
    static func isSpent(_ remaining: Double?) -> Bool {
        guard let remaining, remaining.isFinite else { return false }
        return remaining <= 0
    }

    /// **Zero is not a date**: it is what the route reports with no window.
    static func date(_ seconds: Double?) -> Date? {
        guard let seconds, seconds.isFinite, seconds > 0 else { return nil }
        return Date(timeIntervalSince1970: seconds)
    }

    static func storedKey() -> String? { APIKeyStore.key(for: .v2ex) }
}
