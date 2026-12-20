// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CoreFoundation
import Foundation

/// GitHub Copilot's quotas, from the endpoint its own editor plugins use.
///
/// `GET api.github.com/copilot_internal/user` with a GitHub OAuth token as
/// `Authorization: token …` and the plugins' editor headers. Not public API
/// and can change without notice.
///
/// **The reply reports what is *left*** (`percent_remaining` 90 is 10% spent,
/// as Antigravity and MiniMax); inverted here. Three quotas (`completions`,
/// `chat`, `premium_interactions`); which exist depends on the plan.
struct CopilotUsageService: Sendable {
    private static let endpoint = URL(string: "https://api.github.com/copilot_internal/user")!

    let token: String?

    func fetch() async -> ProviderUsage {
        guard let token = token.flatMap({ $0.isEmpty ? nil : $0 }) else {
            return .unavailable(.copilot, reason: .signedOut)
        }

        var request = URLRequest(url: Self.endpoint)
        // "token", not "Bearer": the endpoint refuses the newer scheme.
        request.setValue("token \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("2025-04-01", forHTTPHeaderField: "X-Github-Api-Version")
        // Asked as a plugin; dropping these has been reported to change the reply.
        request.setValue("vscode/1.96.2", forHTTPHeaderField: "Editor-Version")
        request.setValue("copilot-chat/0.26.7", forHTTPHeaderField: "Editor-Plugin-Version")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request) else {
            return .unavailable(.copilot, reason: .unreachable)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .unavailable(.copilot, reason: .signedOut)
        case 429: return .unavailable(.copilot, reason: .rateLimited)
        default: return .unavailable(.copilot, reason: .serverError)
        }

        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return .unavailable(.copilot, reason: .unreadableReply)
        }

        let windows = Self.windows(from: root)
        guard !windows.isEmpty else { return .unavailable(.copilot, reason: .noLimitsReported) }

        return ProviderUsage(
            account: AccountKey(.copilot),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: Self.planName(root["copilot_plan"] as? String),
            creditBalance: nil
        )
    }

    /// `completions` is included though a reference implementation omits it: on
    /// a free plan it is the largest (2,000 against chat's 200).
    private static let lanes: [(key: String, scope: String)] = [
        ("premium_interactions", "Premium requests"),
        ("chat", "Chat"),
        ("completions", "Completions"),
    ]

    /// Internal so the mapping can be driven against a captured reply.
    static func windows(from root: [String: Any]) -> [UsageWindow] {
        let snapshots = root["quota_snapshots"] as? [String: Any] ?? [:]

        // One reset for the account: per-snapshot `quota_reset_at` is 0. It
        // lands on the first of a month.
        let resets = (root["quota_reset_date_utc"] as? String).flatMap(parseDate)
            ?? (root["quota_reset_date"] as? String).flatMap(parseDate)

        return lanes.compactMap { lane in
            guard let snapshot = snapshots[lane.key] as? [String: Any] else { return nil }
            return window(snapshot, scope: lane.scope, key: lane.key, resets: resets)
        }
    }

    private static func window(
        _ snapshot: [String: Any],
        scope: String,
        key: String,
        resets: Date?
    ) -> UsageWindow? {
        let entitlement = number(snapshot["entitlement"]) ?? 0
        let unlimited = snapshot["unlimited"] as? Bool ?? false

        // A quota the plan lacks has `has_quota: false` and nothing issued. Some
        // token-billed Business seats say false for a quota they did issue
        // (`credits_used` and `entitlement` describe a spent allowance): keep
        // that, drop only the placeholder, which would draw a red ring for
        // something never had. Older replies omit the flag; see below.
        let hasQuota = snapshot["has_quota"] as? Bool
        let creditsUsed = number(snapshot["credits_used"]) ?? 0
        if hasQuota == false, entitlement <= 0, creditsUsed <= 0 { return nil }

        // Without the flag, older replies are told apart by *percentage*: an
        // excluded lane reads 100% remaining with nothing issued, but a lane
        // you have **run out of** also has nothing left, and dropping it hides
        // the alarm. Zero counts alone do not make a placeholder.
        if hasQuota == nil, !unlimited, entitlement <= 0,
           (number(snapshot["remaining"]) ?? 0) <= 0,
           (number(snapshot["percent_remaining"]) ?? 0) >= 100 { return nil }

        // An unlimited lane has no share to show.
        guard !unlimited, let remaining = number(snapshot["percent_remaining"]) else { return nil }

        return UsageWindow(
            id: "copilot.\(key)",
            kind: .monthly,
            scope: scope,
            usedFraction: min(max((100 - remaining) / 100, 0), 1),
            // A sort key, **not** a stated length (28 to 31 days); the clock arc
            // must not divide by it.
            windowSeconds: 30 * 86_400,
            resetsAt: resets,
            reportsLength: false,
            // **Spent is not the same as over the allowance.** With overage
            // permitted a lane keeps working and is billed; Copilot's client
            // treats exhausted as `used >= quota && !overageEnabled && !unlimited`.
            // So `overage_count` above zero is the opposite of blocked, and
            // reading it as spent painted a red ring for someone who chose to
            // pay.
            isExhausted: remaining <= 0 && !(snapshot["overage_permitted"] as? Bool ?? false),
            // With the flag, Copilot's verdict both ways: 100% that may run over
            // is full, not spent. Without it (older replies) 100% is spent.
            reportsExhaustion: snapshot["overage_permitted"] is Bool,
            amounts: quotaAmounts(snapshot)
        )
    }

    /// The credit counter need not share the allowance's scale; use the
    /// reported remainder, never the rounded percentage.
    private static func quotaAmounts(_ snapshot: [String: Any]) -> UsageWindow.Amounts? {
        func count(_ value: Any?) -> Double? {
            if let boxed = value as? NSNumber, CFGetTypeID(boxed) == CFBooleanGetTypeID() {
                return nil
            }
            return number(value)
        }
        guard let limit = count(snapshot["entitlement"]), limit > 0, limit < Double(Int.max),
              let remaining = count(snapshot["quota_remaining"] ?? snapshot["remaining"]),
              remaining >= 0, remaining <= limit else { return nil }
        return .init(used: limit - remaining, remaining: remaining, limit: limit)
    }

    /// Tidied; unfamiliar names pass through.
    static func planName(_ raw: String?) -> String? {
        guard let raw = raw?.trimmingCharacters(in: .whitespaces), !raw.isEmpty else { return nil }
        return switch raw.lowercased() {
        case "individual": "Individual"
        case "free": "Free"
        case "business": "Business"
        case "enterprise": "Enterprise"
        default: raw
        }
    }

    private static func parseDate(_ text: String) -> Date? {
        let iso = ISO8601DateFormatter()
        iso.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = iso.date(from: text) { return date }
        iso.formatOptions = [.withInternetDateTime]
        if let date = iso.date(from: text) { return date }

        let plain = DateFormatter()
        plain.locale = Locale(identifier: "en_US_POSIX")
        plain.timeZone = TimeZone(identifier: "UTC")
        plain.dateFormat = "yyyy-MM-dd"
        return plain.date(from: text)
    }

    private static func number(_ value: Any?) -> Double? {
        if let double = value as? Double { return double }
        if let int = value as? Int { return Double(int) }
        if let number = value as? NSNumber { return number.doubleValue }
        if let text = value as? String { return Double(text) }
        return nil
    }
}
