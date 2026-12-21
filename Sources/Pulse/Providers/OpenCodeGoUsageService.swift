// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The OpenCode Go plan's limits.
///
/// Needs a key, in this order:
///
/// 1. **A key pasted into Settings**. It wins: a stale key left by OpenCode
///    should not override a deliberate choice.
/// 2. **What OpenCode saved** in `~/.local/share/opencode/auth.json`.
///
/// `GET /zen/go/v1/usage` is undocumented (OpenCode's docs cover only model
/// endpoints) and can change without notice.
///
/// **A third way in: the console's session**, read from the browser in
/// Settings for the request log (`OpenCodeConsole`). `GET
/// /console/api/go/status` answers the same three limits in money, not
/// percent. It is asked with no key, or when the key route refused or did not
/// answer, never instead of a working key.
struct OpenCodeGoUsageService: Sendable {
    let enteredKey: String?
    var consoleCookie: String?

    private static let endpoint = URL(string: "https://opencode.ai/zen/go/v1/usage")!

    /// `.apiKey` asks only with the key, `.browserSession` only the console;
    /// pinned, each failure is reported as itself.
    func fetch(source: UsageSource = .automatic) async -> ProviderUsage {
        let key = enteredKey.flatMap({ $0.isEmpty ? nil : $0 }) ?? Self.storedKey()
        switch source {
        case .apiKey:
            guard let key else { return .unavailable(.openCodeGo, reason: .apiKeyMissing) }
            return await fetch(key: key)
        case .browserSession:
            guard let consoleCookie else { return .unavailable(.openCodeGo, reason: .sessionMissing) }
            return await Self.fetchConsole(cookie: consoleCookie)
        default:
            break
        }
        guard let key else {
            if let consoleCookie { return await Self.fetchConsole(cookie: consoleCookie) }
            return .unavailable(.openCodeGo, reason: .apiKeyMissing)
        }

        let byKey = await fetch(key: key)
        // The console stands in only where the key could not answer.
        if case .unavailable(let reason) = byKey.state,
           [.apiKeyRefused, .noPlan, .unreachable, .serverError, .unreadableReply].contains(reason),
           let consoleCookie {
            let byConsole = await Self.fetchConsole(cookie: consoleCookie)
            if case .live = byConsole.state { return byConsole }
        }
        return byKey
    }

    private func fetch(key: String) async -> ProviderUsage {
        var request = URLRequest(url: Self.endpoint)
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request, delegate: NoRedirects()) else {
            return .unavailable(.openCodeGo, reason: .unreachable)
        }

        if let refusal = Self.refusal(status: (response as? HTTPURLResponse)?.statusCode, body: data) {
            return .unavailable(.openCodeGo, reason: refusal)
        }

        guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
            return .unavailable(.openCodeGo, reason: .unreadableReply)
        }

        let windows = Self.windows(from: reply)
        guard !windows.isEmpty else {
            return .unavailable(.openCodeGo, reason: .noLimitsReported)
        }

        return ProviderUsage(
            account: AccountKey(.openCodeGo),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            // Limits only: no plan name or balance, none invented.
            plan: nil,
            creditBalance: nil
        )
    }

    /// Why the usage endpoint said no, or nil for a 200.
    ///
    /// **A 403 is not always the key.** A valid key whose workspace has no Go
    /// subscription is answered `403` with `"type":"EntitlementError"`
    /// ("OpenCode Go subscription required."), measured 2026-10-15; calling
    /// that a refused key sent people to replace a key that worked. A 401, and
    /// any other 403, is the key.
    static func refusal(status: Int?, body: Data) -> ProviderUsage.Unavailability? {
        switch status {
        case 200: return nil
        case 403 where Self.isEntitlementError(body): return .noPlan
        // Not `.signInRequired`: that message names Codex.
        case 401, 403: return .apiKeyRefused
        case 429: return .rateLimited
        default: return .serverError
        }
    }

    private static func isEntitlementError(_ body: Data) -> Bool {
        struct Failure: Decodable {
            struct Detail: Decodable { let type: String? }
            let error: Detail?
        }
        return (try? JSONDecoder().decode(Failure.self, from: body))?.error?.type == "EntitlementError"
    }

    static func storedKey() -> String? {
        let url = URL(fileURLWithPath: ProviderInputs.current.home())
            .appending(path: ".local/share/opencode/auth.json")

        guard
            let data = try? Data(contentsOf: url),
            let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let entry = root["opencode-go"] as? [String: Any],
            let key = entry["key"] as? String,
            !key.isEmpty
        else { return nil }

        return key
    }

    private static let consoleStatus = URL(string: "https://\(OpenCodeConsole.host)/console/api/go/status")!

    static func fetchConsole(cookie: String) async -> ProviderUsage {
        let org: String
        switch await ProviderInputs.current.workspace.resolve(cookie: cookie) {
        case .workspace(let workspace): org = workspace.id
        case .signedOut: return .unavailable(.openCodeGo, reason: .sessionExpired)
        case .failed: return .unavailable(.openCodeGo, reason: .serverError)
        }

        var request = URLRequest(url: consoleStatus)
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue(org, forHTTPHeaderField: "x-org-id")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request, delegate: NoRedirects()) else {
            return .unavailable(.openCodeGo, reason: .unreachable)
        }
        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .unavailable(.openCodeGo, reason: .sessionExpired)
        case 429: return .unavailable(.openCodeGo, reason: .rateLimited)
        default: return .unavailable(.openCodeGo, reason: .serverError)
        }
        guard let status = try? JSONDecoder().decode(ConsoleStatus.self, from: data) else {
            let text = String(decoding: data.prefix(64), as: UTF8.self)
            return .unavailable(.openCodeGo, reason: text.contains("<") ? .sessionExpired : .unreadableReply)
        }
        let windows = windows(from: status)
        guard !windows.isEmpty else {
            return .unavailable(.openCodeGo, reason: status.access == nil ? .noPlan : .noLimitsReported)
        }

        var usage = ProviderUsage(
            account: AccountKey(.openCodeGo),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: status.product == "go" ? "Go" : nil,
            creditBalance: nil
        )
        usage.origin = .webSession
        return usage
    }

    static func hasGoAccess(cookie: String, org: String) async -> Bool {
        var request = URLRequest(url: consoleStatus)
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue(org, forHTTPHeaderField: "x-org-id")
        request.timeoutInterval = 15
        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request, delegate: NoRedirects()),
              (response as? HTTPURLResponse)?.statusCode == 200,
              let status = try? JSONDecoder().decode(ConsoleStatus.self, from: data)
        else { return false }
        return status.access != nil
    }

    /// Internal for the fixture test, like `Reply`. **Only these fields are
    /// decoded**; the payment method and account are not held.
    struct ConsoleStatus: Decodable {
        struct Meter: Decodable {
            let startsAt: String?
            let resetsAt: String?
            /// Strings: micro-cent counts exceed exact JSON numbers.
            let limitMicroCents: String?
            let usedMicroCents: String?
        }

        struct Meters: Decodable {
            let fiveHour: Meter?
            let week: Meter?
            let month: Meter?
        }

        struct Access: Decodable {
            let startsAt: String?
            let endsAt: String?
            let meters: Meters?
        }

        let product: String?
        let access: Access?
    }

    /// Same ids as the key's reply, so a pinned limit sees one plan whichever
    /// route answered. **The fraction is the console's own two figures.**
    /// Lengths are measured where a start is stated (five-hour and weekly; the
    /// monthly starts with the billing period).
    static func windows(from status: ConsoleStatus) -> [UsageWindow] {
        guard let meters = status.access?.meters else { return [] }
        let periodStart = status.access?.endsAt == meters.month?.resetsAt ? status.access?.startsAt : nil
        return [
            consoleWindow(meters.fiveHour, id: "rolling", kind: .fiveHour, seconds: 5 * 3_600, startsAt: meters.fiveHour?.startsAt),
            consoleWindow(meters.week, id: "weekly", kind: .weekly, seconds: 7 * 86_400, startsAt: meters.week?.startsAt),
            consoleWindow(meters.month, id: "monthly", kind: .monthly, seconds: 30 * 86_400, startsAt: periodStart),
        ].compactMap { $0 }
    }

    private static func consoleWindow(
        _ meter: ConsoleStatus.Meter?,
        id: String,
        kind: UsageWindow.Kind,
        seconds: Int,
        startsAt: String?
    ) -> UsageWindow? {
        guard let meter,
              let limit = meter.limitMicroCents.flatMap({ Decimal(string: $0) }), limit > 0,
              let used = meter.usedMicroCents.flatMap({ Decimal(string: $0) })
        else { return nil }

        let fraction = NSDecimalNumber(decimal: used / limit).doubleValue
        let resets = meter.resetsAt.flatMap(Self.date(from:))
        let start = startsAt.flatMap(Self.date(from:))
        let measured = resets.flatMap { end in start.map { Int(end.timeIntervalSince($0)) } }.flatMap { $0 > 0 ? $0 : nil }

        return UsageWindow(
            id: id,
            kind: kind,
            scope: nil,
            usedFraction: min(max(fraction, 0), 1),
            windowSeconds: measured ?? seconds,
            resetsAt: resets,
            // Stated via a start; otherwise nominal, to sort by not divide by.
            reportsLength: measured != nil,
            isExhausted: used >= limit
        )
    }

    /// Internal so a fixture test can hold a reply against this and
    /// `windows(from:)`; do not tidy back to `private`.
    struct Reply: Decodable {
        struct Window: Decodable {
            let status: String?
            let percent: Double?
            let resetsAt: String?
        }

        struct Usage: Decodable {
            let rolling: Window?
            let weekly: Window?
            let monthly: Window?
        }

        let usage: Usage?
    }

    /// Shortest window first.
    static func windows(from reply: Reply) -> [UsageWindow] {
        guard let usage = reply.usage else { return [] }

        return [
            window(usage.rolling, id: "rolling", kind: .fiveHour, seconds: 5 * 3_600),
            window(usage.weekly, id: "weekly", kind: .weekly, seconds: 7 * 86_400),
            // **A month is not thirty days**: reset without a start, so the
            // length only orders the row; as reported it skewed the window
            // clock and burn rate of 28- and 31-day cycles.
            window(usage.monthly, id: "monthly", kind: .monthly, seconds: 30 * 86_400, reportsLength: false),
        ].compactMap { $0 }
    }

    /// The "rolling" window is the five-hour one (measured: the reset lands
    /// five hours out), named so rather than by its key, which stays the id for
    /// pinning. `seconds` only orders rows; weekly and monthly are nominal.
    private static func window(
        _ reported: Reply.Window?,
        id: String,
        kind: UsageWindow.Kind,
        seconds: Int,
        reportsLength: Bool = true
    ) -> UsageWindow? {
        guard let reported, let percent = reported.percent else { return nil }

        return UsageWindow(
            id: id,
            kind: kind,
            scope: nil,
            usedFraction: min(max(percent / 100, 0), 1),
            windowSeconds: seconds,
            resetsAt: reported.resetsAt.flatMap(Self.date(from:)),
            reportsLength: reportsLength,
            // The provider's verdict, not inferred; anything but "ok" is spent
            // (erring towards "blocked").
            isExhausted: (reported.status ?? "ok").lowercased() != "ok"
        )
    }

    /// Per call (`ISO8601DateFormatter` is not `Sendable`); stamps carry milliseconds.
    private static func date(from text: String) -> Date? {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = formatter.date(from: text) { return date }

        formatter.formatOptions = [.withInternetDateTime]
        return formatter.date(from: text)
    }
}
