// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CryptoKit
import Foundation

/// The MiniMax Coding Plan's limits, from its token-plan endpoint.
///
/// **One provider, two sites** (`MiniMaxSite`), each with its own key. They
/// were two providers, MiniMax and MiniMax CN, until they became one choice in
/// Settings.
///
/// `GET {host}/v1/token_plan/remains` with the key as a bearer token, falling
/// back to the older coding-plan path. Undocumented; the parsing follows
/// CodexBar's, the only written account of this reply. The reply states what
/// is *left* (`spent`), figures come as strings or numbers (`number`), and
/// lanes outside the subscription are listed too (`isUnavailable`).
struct MiniMaxUsageService: Sendable {
    let site: MiniMaxSite
    let enteredKey: String?
    private let provider = Provider.minimax

    private var apiHost: String { site.apiHost }

    /// The current path first, then the one it replaced, for older accounts.
    private var endpoints: [URL] {
        [
            URL(string: "\(apiHost)/v1/token_plan/remains")!,
            URL(string: "\(apiHost)/v1/api/openplatform/coding_plan/remains")!,
        ]
    }

    func fetch() async -> ProviderUsage {
        var usage = await read()
        usage.sourceScope = Self.scope(site: site, key: enteredKey)
        return usage
    }

    /// Which site and key a reading came from, so a failed read on one site
    /// never falls back to the other's cached figures. The key is named by its
    /// SHA-256, never by itself. See `QoderUsageService.scope`.
    static func scope(site: MiniMaxSite, key: String?) -> UsageScope? {
        guard let key = key?.trimmingCharacters(in: .whitespacesAndNewlines), !key.isEmpty else { return nil }
        let fingerprint = SHA256.hash(data: Data(key.utf8)).map { String(format: "%02x", $0) }.joined()
        return UsageScope(route: .endpoint, organization: site.apiHost, identity: fingerprint)
    }

    private func read() async -> ProviderUsage {
        guard let key = enteredKey.flatMap({ $0.isEmpty ? nil : $0 }) else {
            return .unavailable(provider, reason: .apiKeyMissing)
        }

        // **Both paths are tried on any failure**, as the reference does: an
        // older-plan account answers 401 on the current path, not 404. The
        // **first** reason is kept, so a refused key on the current path is not
        // masked by a server error from a path the plan does not use.
        var firstProblem: ProviderUsage.Unavailability?
        for endpoint in endpoints {
            switch await attempt(endpoint, key: key) {
            case .success(let usage): return usage
            case .notFound: continue
            case .failed(let reason): firstProblem = firstProblem ?? reason
            }
        }
        return .unavailable(provider, reason: firstProblem ?? .unreachable)
    }

    private enum Attempt {
        case success(ProviderUsage)
        case notFound
        case failed(ProviderUsage.Unavailability)
    }

    private func attempt(_ endpoint: URL, key: String) async -> Attempt {
        var request = URLRequest(url: endpoint)
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request) else {
            return .failed(.unreachable)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 404: return .notFound
        case 401, 403: return .failed(.apiKeyRefused)
        case 429: return .failed(.rateLimited)
        default: return .failed(.serverError)
        }

        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return .failed(.unreadableReply)
        }

        // The service's own verdict, which is not the HTTP status: a refused
        // key comes back as a perfectly good 200 with a non-zero status here.
        if let verdict = Self.statusVerdict(base: root["base_resp"] as? [String: Any]) {
            return .failed(verdict)
        }

        let payload = Self.payload(from: root)
        let windows = Self.windows(from: payload, provider: provider)
        guard !windows.isEmpty else { return .failed(.noLimitsReported) }

        return .success(ProviderUsage(
            account: AccountKey(provider),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: Self.first(payload, of: [
                "current_subscribe_title", "plan_name", "combo_title", "current_plan_title",
            ]),
            creditBalance: Self.balance(payload, of: [
                "points_balance", "point_balance", "credits_balance", "credit_balance", "balance",
            ])
        ))
    }

    /// Internal so a test can drive it without a network call.
    /// **Not every non-zero status is a bad key.** 1004, or a message about a
    /// credential, is; the rest are server trouble. Nil when the service
    /// reports no problem.
    static func statusVerdict(base: [String: Any]?) -> ProviderUsage.Unavailability? {
        let status = Self.number(base?["status_code"]) ?? 0
        guard status != 0 else { return nil }
        let said = (base?["status_msg"] as? String)?.lowercased() ?? ""
        let credential = status == 1004
            || ["token", "auth", "login", "cookie", "credential"].contains(where: said.contains)
        return credential ? .apiKeyRefused : .serverError
    }

    /// Internal so a test can drive it without a network call.
    /// **The payload is not always wrapped in `data`.** Most of the reference
    /// decoder's captured replies are unwrapped; reading only `data` reported a
    /// working account as "no limits reported".
    static func payload(from root: [String: Any]) -> [String: Any] {
        (root["data"] as? [String: Any]) ?? root
    }

    /// Internal so the mapping can be driven against captured replies; do not
    /// tidy it back to `private`.
    static func windows(from payload: [String: Any]?, provider: Provider) -> [UsageWindow] {
        let models = (payload?["model_remains"] as? [[String: Any]]) ?? []

        return models.enumerated().flatMap { index, model -> [UsageWindow] in
            let name = (model["model_name"] as? String)?
                .trimmingCharacters(in: .whitespaces).nilWhenEmpty
            // "general" is the plan itself rather than a model, so it is left
            // unscoped — a row reading "5-hour limit · general" says nothing.
            let scope = (name?.lowercased() == "general" ? nil : name)?.nilWhenEmpty

            // **The id must be unique within one reading**: `ForEach` identity
            // and pinned windows depend on it, so a nameless lane uses its
            // position.
            let key = name ?? "lane\(index)"

            return [
                interval(model, scope: scope, key: key, provider: provider),
                weekly(model, scope: scope, key: key, provider: provider),
            ].compactMap { $0 }
        }
        .sorted { $0.windowSeconds < $1.windowSeconds }
    }

    /// The short window. Its length comes only from the timestamps; without
    /// them it is dropped rather than given an invented length.
    private static func interval(
        _ model: [String: Any],
        scope: String?,
        key: String,
        provider: Provider
    ) -> UsageWindow? {
        guard !isUnavailable(
            status: number(model["current_interval_status"]),
            total: number(model["current_interval_total_count"]),
            remainingPercent: number(model["current_interval_remaining_percent"])
        ) else { return nil }

        guard let used = spent(
                  percentRemaining: number(model["current_interval_remaining_percent"]),
                  total: number(model["current_interval_total_count"]),
                  left: number(model["current_interval_usage_count"])
              ),
              let start = number(model["start_time"]),
              let end = number(model["end_time"]),
              end > start
        else { return nil }

        // Sub-second intervals would floor to zero and read as "0-hour limit".
        let seconds = Int((end - start) / 1000)
        guard seconds > 0 else { return nil }
        return UsageWindow(
            id: "\(provider.rawValue).\(key).interval",
            kind: kind(forSeconds: seconds),
            scope: scope,
            usedFraction: used / 100,
            windowSeconds: seconds,
            resetsAt: Date(timeIntervalSince1970: end / 1000)
        )
    }

    /// The weekly window. Unlike the one above this one names its own length,
    /// so it survives a reply that omits the timestamps.
    private static func weekly(
        _ model: [String: Any],
        scope: String?,
        key: String,
        provider: Provider
    ) -> UsageWindow? {
        guard !isUnavailable(
            status: number(model["current_weekly_status"]),
            total: number(model["current_weekly_total_count"]),
            remainingPercent: number(model["current_weekly_remaining_percent"])
        ) else { return nil }

        guard let used = spent(
            percentRemaining: number(model["current_weekly_remaining_percent"]),
            total: number(model["current_weekly_total_count"]),
            left: number(model["current_weekly_usage_count"])
        ) else { return nil }

        return UsageWindow(
            id: "\(provider.rawValue).\(key).weekly",
            kind: .weekly,
            scope: scope,
            usedFraction: used / 100,
            windowSeconds: 7 * 86_400,
            resetsAt: number(model["weekly_end_time"]).map { Date(timeIntervalSince1970: $0 / 1000) }
        )
    }

    /// A lane the schema has but this subscription does not: status 3, zero
    /// counts and 100% remaining, such as a video lane on a plan with no video.
    /// Shown, it would be a ring pinned at 0%. A genuinely unlimited lane has
    /// the same shape and no percentage worth showing either.
    private static func isUnavailable(status: Double?, total: Double?, remainingPercent: Double?) -> Bool {
        status == 3 && (total ?? 0) == 0 && (remainingPercent ?? 0) >= 100
    }

    /// How much of the lane is gone, 0...100, or nil when the reply says
    /// nothing usable about it.
    ///
    /// **Everything here is stated as what is *left*.** A percentage of 96 is
    /// 4 spent, and despite its name `current_interval_usage_count` is the
    /// **remaining** quota. The percentage is preferred; the counts are the
    /// fallback and all the older endpoint returns.
    private static func spent(percentRemaining: Double?, total: Double?, left: Double?) -> Double? {
        if let percentRemaining { return min(max(100 - percentRemaining, 0), 100) }
        guard let total, total > 0, let left else { return nil }
        return min(max((total - left) / total * 100, 0), 100)
    }

    private static func kind(forSeconds seconds: Int) -> UsageWindow.Kind {
        switch seconds {
        case 5 * 3600: .fiveHour
        case 7 * 86_400: .weekly
        case 30 * 86_400: .monthly
        default: .other(seconds: seconds)
        }
    }

    /// The first of several names that carries a usable string; which one a
    /// reply uses varies by account. Internal so `MiniMaxParsingTests` can
    /// drive it; do not tidy it back.
    static func first(_ payload: [String: Any]?, of keys: [String]) -> String? {
        for key in keys {
            if let text = (payload?[key] as? String)?.trimmingCharacters(in: .whitespaces),
               !text.isEmpty { return text }
        }
        return nil
    }

    /// Internal so `MiniMaxParsingTests` can drive it; do not tidy it back.
    static func balance(_ payload: [String: Any]?, of keys: [String]) -> String? {
        guard let points = keys.lazy.compactMap({ number(payload?[$0]) }).first(where: { $0 > 0 })
        else { return nil }
        let count = Int(points).formatted(.number.locale(LocalizationSource.locale))
        return .localized("\("\(count)") points")
    }

    /// **Every figure in this reply can be a string or a number**, sometimes
    /// the same field in two different replies.
    static func number(_ value: Any?) -> Double? {
        if let double = value as? Double { return double }
        if let int = value as? Int { return Double(int) }
        if let number = value as? NSNumber { return number.doubleValue }
        if let text = value as? String {
            return Double(text.trimmingCharacters(in: .whitespacesAndNewlines))
        }
        return nil
    }
}

private extension String {
    var nilWhenEmpty: String? { isEmpty ? nil : self }
}

/// Which MiniMax storefront the key belongs to: the international and
/// mainland sites are two accounts on two hosts, and a key for one is refused
/// by the other. Each site keeps its own key (`keySlot`).
enum MiniMaxSite: String, CaseIterable, Codable, Sendable {
    case international
    case china

    var apiHost: String {
        switch self {
        case .international: "https://api.minimax.io"
        case .china: "https://api.minimaxi.com"
        }
    }

    /// What the site picker shows: the domain people name the two by.
    var label: String {
        switch self {
        case .international: "minimax.io"
        case .china: "minimaxi.com"
        }
    }

    /// Where this site's key is kept beside the provider's (`APIKeyStore`).
    /// The international one keeps the provider's own entry, which is where
    /// every MiniMax key was before there were two sites to choose between.
    var keySlot: String? {
        switch self {
        case .international: nil
        case .china: "minimaxi.com"
        }
    }
}
