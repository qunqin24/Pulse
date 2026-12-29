// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// omp pass, the subscription Oh My Pi sells for its models (Stencil Cloud): a
/// five-hour and a weekly limit, each a fraction the service itself reports.
///
/// Read with a personal key the user pastes, from the route omp asks:
/// `GET https://cloud.stencil.so/v1/usage`. The shape is second-hand — taken from
/// omp's own reader and its tests, not from a captured reply — and the fixture in
/// the tests says so.
///
/// **omp's own login is not read.** omp seals it, where it can, under a key in the login
/// keychain and renews it itself; a personal key asks for neither.
extension ProviderProfile {
    static let ompPass = ProviderProfile(
        displayName: "omp pass",
        iconResource: "omp",
        credential: .apiKey(optional: false),
        accessDescription: { .localized("Uses only the API key you enter in Settings. No Keychain prompt.") },
        keySubtitle: { .localized("From the Keys page on cloud.stencil.so. Stored encrypted on this Mac.") },
        setupSlug: "omp-pass",
        fetch: { await OmpPassUsageService.fetch($0) }
    )
}

enum OmpPassUsageService {
    static let endpoint = URL(string: "https://cloud.stencil.so/v1/usage")!

    static func fetch(_ context: ProfileContext, session: URLSession? = nil) async -> ProviderUsage {
        guard let key = context.trimmedCredential else { return context.unavailable(.apiKeyMissing) }
        switch await ProfileHTTP.data(for: ProfileHTTP.bearer(endpoint, token: key), session: session) {
        case .failure(let reason):
            return context.unavailable(reason)
        case .success(let data):
            return reading(from: data, context: context)
        }
    }

    private struct Reply: Decodable {
        struct Plan: Decodable {
            let name: String?
            let status: String?
            let exempt: Flag?
        }

        /// True only where the service says so; a shape nobody has seen is not a reason
        /// to refuse the whole reply.
        struct Flag: Decodable {
            let isSet: Bool
            init(from decoder: any Decoder) throws {
                isSet = (try? decoder.singleValueContainer().decode(Bool.self)) ?? false
            }
        }

        struct Window: Decodable {
            let usedFraction: Double?
            let resetsAt: Double?
            let state: String?
        }

        struct Windows: Decodable {
            let rolling5h: Window?
            let weekly7d: Window?
        }

        let plan: Plan?
        let windows: Windows?
    }

    static func reading(from data: Data, context: ProfileContext, now: Date = ProviderInputs.current.now()) -> ProviderUsage {
        guard let reply = try? JSONDecoder().decode(Reply.self, from: data), reply.plan != nil || reply.windows != nil
        else { return context.unavailable(.unreadableReply) }
        // Without a pass there is nothing to limit; the service's own site shows no windows then.
        if ["none", "canceled"].contains(reply.plan?.status) { return context.unavailable(.noPlan) }

        let windows = [
            window("omppass.five_hour", .fiveHour, 5 * 3_600, reply.windows?.rolling5h),
            window("omppass.weekly", .weekly, 7 * 86_400, reply.windows?.weekly7d),
        ].compactMap { $0 }
        guard !windows.isEmpty else {
            // An unmetered account has no limits, and those it had before are over: only
            // `.noPlan` takes the kept ones away (`UsageCache.confirmsNoPlan`).
            return context.unavailable(reply.plan?.exempt?.isSet == true ? .noPlan : .noLimitsReported)
        }
        let plan = reply.plan?.name?.trimmingCharacters(in: .whitespacesAndNewlines)
        return context.reading(windows, plan: plan?.isEmpty == false ? plan : nil, at: now)
    }

    private static func window(
        _ id: String, _ kind: UsageWindow.Kind, _ seconds: Int, _ window: Reply.Window?
    ) -> UsageWindow? {
        guard let window, let used = window.usedFraction, used.isFinite, used >= 0 else { return nil }
        return UsageWindow(
            id: id, kind: kind, scope: nil, usedFraction: used, windowSeconds: seconds,
            resetsAt: date(window.resetsAt), isExhausted: window.state == "exhausted" || used >= 1
        )
    }

    /// Seconds, or milliseconds, which omp's reader takes too.
    private static func date(_ stamp: Double?) -> Date? {
        guard let stamp, stamp > 0 else { return nil }
        return Date(timeIntervalSince1970: stamp < 1e12 ? stamp : stamp / 1_000)
    }
}
