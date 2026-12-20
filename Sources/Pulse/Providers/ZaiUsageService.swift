// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The GLM Coding Plan's limits, from Zhipu's quota endpoint.
///
/// **Two providers, one service.** Z.ai and BigModel are the international and
/// mainland storefronts, same JSON at the same path on different hosts, but
/// separate accounts: a key for one is refused by the other. CodexBar uses one
/// provider with a region switch; Pulse gives each a ring so a mainland-only
/// user need not know the other exists.
///
/// `GET {host}/api/monitor/usage/quota/limit` with the key as a bearer token.
/// Undocumented; the parsing follows CodexBar's.
///
/// **The reply wraps its payload in a status of its own** (`success` and
/// `code`, both 200). A refused key comes back as HTTP 200 with
/// `success: false`, so reading only the status line would report an empty
/// plan rather than a bad key.
struct ZaiUsageService: Sendable {
    let provider: Provider
    let enteredKey: String?

    private var host: String {
        provider == .glmCoding ? "https://open.bigmodel.cn" : "https://api.z.ai"
    }

    private var endpoint: URL {
        URL(string: "\(host)/api/monitor/usage/quota/limit")!
    }

    /// A key already on this Mac (written by the relay and console tools that
    /// set GLM up), for the mainland plan only. **Never consulted for the
    /// international route**: a BigModel key sent to `api.z.ai` would report a
    /// refused key for a plan the user does not have.
    ///
    /// Only the first readable line is taken, **carefully**.
    /// `split(separator: "\n")` does not cut a CRLF file (Swift treats `\r\n`
    /// as one Character) and `CharacterSet.whitespaces` holds neither CR nor
    /// LF, so a Windows-written file yielded the whole thing as the "key".
    /// `URLRequest.setValue` silently *discards* a header value containing a
    /// newline, so the request went out with no `Authorization`, got 401 and
    /// was reported as a refused key.
    static func storedKey(for provider: Provider) -> String? {
        guard provider == .glmCoding else { return nil }
        let home = URL(fileURLWithPath: ProviderInputs.current.home())
        let candidates = [
            ".coding-relay/glm-api-key",
            ".config/bigmodel/api_key",
            ".config/zhipu/api_key",
        ]
        for path in candidates {
            guard let text = try? String(contentsOf: home.appending(path: path), encoding: .utf8)
            else { continue }
            let key = text
                .split(whereSeparator: \.isNewline).first?
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if !key.isEmpty { return key }
        }
        return nil
    }

    /// Quota and history must use the same login. Only Automatic may fall
    /// back from an empty field to a saved CLI key.
    static func key(for source: UsageSource, enteredKey: String?, saved: @autoclosure () -> String?) -> String? {
        let entered = enteredKey.flatMap { $0.isEmpty ? nil : $0 }
        return switch source {
        case .apiKey: entered
        case .savedLogin: saved()
        default: entered ?? saved()
        }
    }

    static func historyKey(for provider: Provider, source: UsageSource) -> String? {
        key(for: source, enteredKey: source == .savedLogin ? nil : APIKeyStore.key(for: provider),
            saved: storedKey(for: provider))
    }

    func fetch(source: UsageSource = .automatic) async -> ProviderUsage {
        let key = Self.key(for: source, enteredKey: enteredKey, saved: Self.storedKey(for: provider))
        guard let key else {
            return .unavailable(provider, reason: source == .savedLogin ? .localLoginMissing : .apiKeyMissing)
        }

        var request = URLRequest(url: endpoint)
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request) else {
            return .unavailable(provider, reason: .unreachable)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .unavailable(provider, reason: .apiKeyRefused)
        case 429: return .unavailable(provider, reason: .rateLimited)
        default: return .unavailable(provider, reason: .serverError)
        }

        guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
            return .unavailable(provider, reason: .unreadableReply)
        }

        // A refused key arrives as HTTP 200, so the envelope is the only place
        // to see it. **Not every refusal is about the key**: a 500 or rate
        // limit arrives the same way, and the envelope's code says which.
        guard reply.success == true, reply.code == 200 else {
            return .unavailable(provider, reason: Self.problem(reply))
        }

        let windows = Self.windows(from: reply.data?.limits ?? [], provider: provider)
        guard !windows.isEmpty else {
            return .unavailable(provider, reason: .noLimitsReported)
        }

        return ProviderUsage(
            account: AccountKey(provider),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: reply.data?.planLabel,
            creditBalance: nil
        )
    }

    /// **The mainland host answers in Chinese**, so English-only keywords never
    /// matched and everything fell through to the code, which only knew HTTP's
    /// numbers. Measured live: a key of the wrong shape gets
    /// `401 令牌已过期或验证不正确`, a well-formed unknown key
    /// `1000 身份验证失败。`, a missing header `1001`. The common case, a key
    /// from the *other* region, was reported as "the service returned an
    /// error". Internal so `ZaiErrorTests` can hold it against live envelopes.
    static func problem(_ reply: Reply) -> ProviderUsage.Unavailability {
        let said = (reply.msg ?? "").lowercased()

        // **Checked first, because the code is useless here.** A working key
        // with no running subscription answers `500` with this sentence; 500
        // alone would say the service broke. English on both hosts.
        if said.contains("coding plan") { return .zaiNoCodingPlan }

        let authWords = [
            "token", "auth", "key", "unauthor", "forbidden", "credential",
            // Matched as text: the vendor's private code numbering is not
            // published in full.
            "身份验证", "鉴权", "认证", "令牌", "未授权", "无权限", "密钥"
        ]
        if authWords.contains(where: said.contains) { return .apiKeyRefused }

        return switch reply.code ?? 0 {
        case 401, 403: .apiKeyRefused
        case 429: .rateLimited
        // Zhipu's 1000-series is authentication. Only 1000 and 1001 are
        // measured; sending someone to check their key is the better mistake
        // than reporting a working service as broken.
        case 1000...1099: .apiKeyRefused
        default: .serverError
        }
    }

    /// Internal so the mapping can be driven against captured JSON.
    static func windows(from limits: [Reply.Limit], provider: Provider) -> [UsageWindow] {
        limits.enumerated().compactMap { window(from: $1, at: $0, provider: provider) }
            .sorted { $0.windowSeconds < $1.windowSeconds }
    }

    private static func window(from limit: Reply.Limit, at index: Int, provider: Provider) -> UsageWindow? {
        // Only these three carry a quota; anything new is left out, not guessed at.
        guard let type = limit.type,
              ["TOKENS_LIMIT", "CREDIT_LIMIT", "TIME_LIMIT"].contains(type),
              let unit = limit.unit,
              let number = limit.number
        else { return nil }

        guard let minutes = Self.minutes(unit: unit, number: number, type: type),
              let used = Self.usedFraction(limit)
        else { return nil }

        return UsageWindow(
            // The position is in the id because two limits can share a type and
            // duration; ids are the pin match and `ForEach` identity.
            id: "\(provider.rawValue).\(type).\(unit)-\(number).\(index)",
            kind: Self.kind(forMinutes: minutes),
            // The MCP lane is a different allowance; this tells equal-length rows apart.
            scope: type == "TIME_LIMIT" ? "MCP" : nil,
            usedFraction: used / 100,
            windowSeconds: minutes * 60,
            resetsAt: limit.nextResetTime.map { Date(timeIntervalSince1970: $0 / 1000) }
        )
    }

    /// An unrecognised `unit` means the length cannot be read, and the window
    /// is dropped rather than given an invented one (as Antigravity's buckets).
    private static func minutes(unit: Int, number: Int, type: String) -> Int? {
        // A monthly MCP allowance is reported as "1 minute", a marker, not a
        // duration: literally it would sort above a five-hour limit.
        if type == "TIME_LIMIT", unit == 5, number == 1 { return 30 * 24 * 60 }

        let perUnit: [Int: Int] = [1: 1440, 3: 60, 5: 1, 6: 10080]
        guard number > 0, let multiplier = perUnit[unit] else { return nil }
        return UsageWindow.length(number, unitSeconds: multiplier * 60).map { $0 / 60 }
    }

    private static func kind(forMinutes minutes: Int) -> UsageWindow.Kind {
        switch minutes {
        case 300: .fiveHour
        case 10080: .weekly
        case 43200: .monthly
        default: .other(seconds: minutes * 60)
        }
    }

    /// 0...100.
    private static func usedFraction(_ limit: Reply.Limit) -> Double? {
        // Counts first: `percentage` is a whole number, these are finer.
        // `remaining` is what is *left*; `currentValue` is the spend directly
        // and wins when both are present.
        if let usage = limit.usage, usage > 0 {
            var used: Double?
            if let remaining = limit.remaining {
                used = max(usage - remaining, limit.currentValue ?? (usage - remaining))
            } else if let current = limit.currentValue {
                used = current
            }
            if let used { return min(max(min(used, usage) / usage * 100, 0), 100) }
        }

        // **Nil rather than zero**: a missing reading drawn as 0% would show a
        // green ring for an account that may be out of quota.
        guard let percentage = limit.percentage else { return nil }
        return min(max(percentage, 0), 100)
    }

    struct Reply: Decodable, Sendable {
        let success: Bool?
        let code: Int?
        let msg: String?
        let data: Payload?

        struct Payload: Decodable, Sendable {
            let limits: [Limit]?
            /// Under whichever of five keys the tier uses; passed through verbatim.
            let planName: String?
            let plan: String?
            let planType: String?
            let packageName: String?
            let level: String?

            var planLabel: String? {
                [planName, plan, planType, packageName, level]
                    .compactMap { $0?.trimmingCharacters(in: .whitespaces) }
                    .first { !$0.isEmpty }
            }

            enum CodingKeys: String, CodingKey {
                case limits, planName, plan, packageName, level
                case planType = "plan_type"
            }
        }

        /// `Double`, not `Int`: a service starting to report `12.5` for `12`
        /// would otherwise fail the whole reply and blank the ring.
        struct Limit: Decodable, Sendable {
            let type: String?
            let unit: Int?
            let number: Int?
            let percentage: Double?
            let usage: Double?
            let currentValue: Double?
            let remaining: Double?
            let nextResetTime: Double?
        }
    }
}

extension ZaiUsageService {
    /// The statistics endpoint the console draws its charts from. It covers
    /// every machine on the account, but reports one token total per model per
    /// bucket with no input/output/cache split, so nothing can be priced; the
    /// ledger says so through `origin` and the card drops its money column.
    ///
    /// Measured against `open.bigmodel.cn` on 2026-09-07: granularity follows
    /// the span (hourly up to about a week, daily beyond) and a **span of 90
    /// days is refused** with a 500.
    static let historyDays = 30

    struct Statistics: Decodable, Sendable {
        struct Payload: Decodable, Sendable {
            /// `yyyy-MM-dd HH:mm` when hourly, `yyyy-MM-dd` when daily; the
            /// label's shape says which.
            let xTime: [String]?
            /// `Double`, not `Int`, for the reason `Reply.Limit` records.
            let tokensUsage: [Double]?
            let modelDataList: [Series]?

            enum CodingKeys: String, CodingKey {
                case xTime = "x_time"
                case tokensUsage, modelDataList
            }
        }

        struct Series: Decodable, Sendable {
            let modelName: String?
            let tokensUsage: [Double]?
        }

        let success: Bool?
        let code: Int?
        let data: Payload?
    }

    /// An empty chart has several causes and the sentence under it is a claim
    /// about the account, so they cannot share a return value: no key (nothing
    /// asked), a dropped connection (nothing came back), an unused account (a
    /// correct empty answer). Saying one for another reports something Pulse
    /// did not witness.
    enum HistoryRead: Sendable {
        /// The ledger may still be empty: a real answer for an unused account.
        case answered(UsageLedger)
        /// No key stored, so nothing left this Mac.
        case notConfigured
        /// The account is switched off, so Pulse deliberately did not ask.
        case notAsked
        /// The request did not get through, or came back unreadable.
        case failed
    }

    func history() async -> HistoryRead {
        // Both callers have resolved the selected route with historyKey.
        guard let key = enteredKey, !key.isEmpty else { return .notConfigured }

        let now = ProviderInputs.current.now()
        var request = URLRequest(url: Self.statisticsURL(from: now, days: Self.historyDays, host: host))
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 20

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200,
              let reply = try? JSONDecoder().decode(Statistics.self, from: data),
              reply.success == true, reply.code == 200,
              let payload = reply.data
        else { return .failed }

        // Success is an answer: nil from `ledger(from:)` means nothing spent in
        // the window, an empty ledger, not a read failure.
        return .answered(Self.ledger(from: payload) ?? .empty)
    }

    /// The span is local wall-clock, no zone, seconds included.
    /// **`host` has no default, deliberately.** It had one and a call site
    /// omitted it: a z.ai subscriber's bearer token went to `open.bigmodel.cn`,
    /// which refused it, and the pane said the account had never been used.
    static func statisticsURL(from now: Date, days: Int, host: String) -> URL {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd HH:mm:ss"

        let calendar = Calendar.current
        let start = calendar.startOfDay(for: calendar.date(byAdding: .day, value: -days, to: now) ?? now)

        var components = URLComponents(string: "\(host)/api/monitor/usage/model-usage")!
        components.queryItems = [
            URLQueryItem(name: "startTime", value: formatter.string(from: start)),
            URLQueryItem(name: "endTime", value: formatter.string(from: now))
        ]
        return components.url!
    }

    /// The server may have answered in hours; the card charts days.
    static func ledger(from payload: Statistics.Payload) -> UsageLedger? {
        guard let labels = payload.xTime, !labels.isEmpty else { return nil }

        let totals = payload.tokensUsage ?? []
        var byDay: [Date: Int] = [:]
        var modelsByDay: [Date: [String: Int]] = [:]

        for (index, label) in labels.enumerated() {
            guard let day = Self.day(from: label) else { continue }

            var fromModels = 0
            for series in payload.modelDataList ?? [] {
                guard let name = series.modelName,
                      let counts = series.tokensUsage,
                      index < counts.count,
                      counts[index] > 0
                else { continue }
                let tokens = Int(counts[index].rounded())
                modelsByDay[day, default: [:]][name, default: 0] += tokens
                fromModels += tokens
            }

            // **The total series is preferred, not required**: a missing or short
            // `tokensUsage` beside a populated `modelDataList` used to discard
            // the whole history.
            let total = index < totals.count ? Int(totals[index].rounded()) : fromModels
            if total > 0 { byDay[day, default: 0] += total }
        }

        guard !byDay.isEmpty else { return nil }

        // **Every day between first and last, empty ones included.**
        // `DailyTokensChart` draws one equal-width bar per element with no date
        // axis, so only busy days would make a fortnight off look like a
        // weekend. The transcript path fills gaps the same way.
        let calendar = Calendar.current
        guard let first = byDay.keys.min(), let last = byDay.keys.max() else { return nil }

        var days: [LedgerDay] = []
        var cursor = first
        while cursor <= last {
            days.append(
                LedgerDay(
                    date: cursor,
                    tokens: byDay[cursor] ?? 0,
                    // Counted but not priceable from what the service reports.
                    cost: 0,
                    unpricedTokens: byDay[cursor] ?? 0,
                    models: modelsByDay[cursor] ?? [:]
                )
            )
            guard let next = calendar.date(byAdding: .day, value: 1, to: cursor), next > cursor else { break }
            cursor = next
        }

        return UsageLedger(
            origin: .providerStatistics,
            days: days,
            earliest: days.first?.date,
            unpricedModels: [],
            modelNames: [:],
            // Rate-window spend needs the moment work happened; a day bucket cannot.
            slots: []
        )
    }

    static func day(from label: String) -> Date? {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter.date(from: String(label.prefix(10)))
    }
}
