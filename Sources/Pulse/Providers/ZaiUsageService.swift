// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The GLM Coding Plan's limits, from Zhipu's quota endpoint.
///
/// **Two providers, one service.** Z.ai and BigModel are the same company's
/// international and mainland storefronts, answering the same JSON at the same
/// path on different hosts — but they are separate accounts with separate
/// keys, and a key for one is refused by the other. CodexBar models this as
/// one provider with a region switch; Pulse gives each a ring, because someone
/// with only the mainland plan should not have to know that an international
/// one exists to configure their own.
///
/// `GET {host}/api/monitor/usage/quota/limit`, with the key as a bearer token.
/// Undocumented, like most of the routes here, and it can change without
/// notice. The parsing follows CodexBar's, which is the only written account
/// of this reply that exists.
///
/// **The reply wraps its payload in a status of its own** — `success` and
/// `code`, both of which have to say 200 even when HTTP did. A refused key
/// comes back as HTTP 200 with `success: false`, so reading only the status
/// line would report an empty plan rather than a bad key.
struct ZaiUsageService: Sendable {
    /// Which storefront this instance is for. It decides the host, the
    /// account the answer belongs to, and nothing else.
    let provider: Provider
    let enteredKey: String?

    /// The two hosts. `api.z.ai` is the international one; mainland accounts
    /// live on BigModel and are not reachable there.
    private var host: String {
        provider == .glmCoding ? "https://open.bigmodel.cn" : "https://api.z.ai"
    }

    private var endpoint: URL {
        URL(string: "\(host)/api/monitor/usage/quota/limit")!
    }

    /// A key already sitting on this Mac, for the mainland plan only.
    ///
    /// The relay and console tools that set GLM up write the key to a
    /// one-line file, so anyone already using it configures nothing. **Never
    /// consulted for the international route**: they are separate accounts,
    /// and quietly sending a BigModel key to `api.z.ai` would report a refused
    /// key for a plan the user does not have.
    ///
    /// Only the first readable line is taken, and it is taken **carefully**.
    /// `split(separator: "\n")` does not cut a CRLF file at all — Swift treats
    /// `\r\n` as one Character — and `CharacterSet.whitespaces` holds neither
    /// CR nor LF, so a file written on Windows yielded the whole thing as the
    /// "key". `URLRequest.setValue` then silently *discards* a header value
    /// containing a newline, so the request went out with no `Authorization`
    /// at all, came back 401, and was reported as a refused key — about a key
    /// that was correct, in a Settings field that was empty because it came
    /// from a file.
    static func storedKey(for provider: Provider) -> String? {
        guard provider == .glmCoding else { return nil }
        let home = URL(fileURLWithPath: NSHomeDirectory())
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

    /// GLM's `.apiKey` takes only the pasted key, `.savedLogin` only the
    /// file; z.ai has the one route.
    func fetch(source: UsageSource = .automatic) async -> ProviderUsage {
        // What the user pasted wins, so a stale file cannot quietly override a
        // deliberate choice — the same order OpenCode Go's two sources take.
        let entered = enteredKey.flatMap { $0.isEmpty ? nil : $0 }
        let key: String? = switch source {
        case .apiKey: entered
        case .savedLogin: Self.storedKey(for: provider)
        default: entered ?? Self.storedKey(for: provider)
        }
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

        // The envelope's own verdict. A key the service refuses arrives here as
        // a perfectly good HTTP 200, so this is the only place it can be seen.
        //
        // **But not every refusal is about the key.** A 500 or a rate limit
        // arrives the same way, and reporting those as a bad key sends the user
        // to check a credential that is fine. The envelope's own code says
        // which, so it is read rather than assumed.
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
            observedAt: Date(),
            state: .live,
            plan: reply.data?.planLabel,
            creditBalance: nil
        )
    }

    /// What the envelope's refusal actually was.
    ///
    /// **The keywords used to be English only, and the mainland host answers
    /// in Chinese**, so nothing ever matched and everything fell through to
    /// the code — which only knew HTTP's numbers. Measured against the live
    /// endpoint: a key of the wrong shape gets `401 令牌已过期或验证不正确`,
    /// a well-formed key that the host does not recognise gets
    /// `1000 身份验证失败。`, and a missing header gets `1001`. Only the first
    /// was mapped, so the common case — a key from the *other* region, which
    /// is the right shape and the wrong account — was reported as "the service
    /// returned an error" and sent people looking for an outage.
    /// Internal so the mapping can be held against the envelopes the live
    /// endpoint actually returns. See `ZaiErrorTests`.
    static func problem(_ reply: Reply) -> ProviderUsage.Unavailability {
        let said = (reply.msg ?? "").lowercased()

        // **Checked before anything else, because the code is useless here.**
        // A working key on an account with no running subscription answers
        // `500` — the vendor's generic number — with this sentence, and 500
        // alone would say the service broke. The phrase is embedded in English
        // on both hosts, so one test covers both wordings.
        if said.contains("coding plan") { return .zaiNoCodingPlan }

        let authWords = [
            "token", "auth", "key", "unauthor", "forbidden", "credential",
            // The same sentences from the mainland host. Matched as text
            // because the code list below cannot be complete: this is one
            // vendor's private numbering, and it is not published in full.
            "身份验证", "鉴权", "认证", "令牌", "未授权", "无权限", "密钥"
        ]
        if authWords.contains(where: said.contains) { return .apiKeyRefused }

        return switch reply.code ?? 0 {
        // HTTP's numbers, which this envelope also uses.
        case 401, 403: .apiKeyRefused
        case 429: .rateLimited
        // Zhipu's own 1000-series is authentication. 1000 and 1001 are
        // measured; the rest of the band is documented as the same family and
        // sending somebody to check their key is the better mistake — the
        // alternative reported a working service as broken.
        case 1000...1099: .apiKeyRefused
        default: .serverError
        }
    }

    // MARK: - The reply

    /// Internal so the mapping can be driven against captured JSON: the field
    /// names are undocumented and the arithmetic below is the whole feature.
    static func windows(from limits: [Reply.Limit], provider: Provider) -> [UsageWindow] {
        limits.enumerated().compactMap { window(from: $1, at: $0, provider: provider) }
            // Shortest first, so a five-hour limit is read before a weekly one.
            .sorted { $0.windowSeconds < $1.windowSeconds }
    }

    private static func window(from limit: Reply.Limit, at index: Int, provider: Provider) -> UsageWindow? {
        // Only these three carry a quota. Anything else the service starts
        // reporting is left out rather than shown under a heading guessed at.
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
            // a duration. Ids are what a pinned window is matched on and the
            // identity three `ForEach`es use, so a collision leaves rows
            // undefined and a pin unresolvable.
            id: "\(provider.rawValue).\(type).\(unit)-\(number).\(index)",
            kind: Self.kind(forMinutes: minutes),
            // The MCP lane is a different allowance from the coding quota, and
            // saying so is the only way two rows of the same length tell apart.
            scope: type == "TIME_LIMIT" ? "MCP" : nil,
            usedFraction: used / 100,
            windowSeconds: minutes * 60,
            resetsAt: limit.nextResetTime.map { Date(timeIntervalSince1970: $0 / 1000) }
        )
    }

    /// How long the window runs.
    ///
    /// The reply states a `unit` code and a `number` of them. An unrecognised
    /// unit means the length cannot be read, and a window with no length can
    /// be neither named nor sorted — so it is dropped rather than given an
    /// invented one, the same rule Antigravity's buckets follow.
    private static func minutes(unit: Int, number: Int, type: String) -> Int? {
        // A monthly MCP allowance is reported as "1 minute", which is a marker
        // rather than a duration — taken literally it would sort above a
        // five-hour limit and claim to reset every minute.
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

    /// How much of the limit is gone, 0...100.
    ///
    /// `percentage` is what the service intends to be read, but it is a whole
    /// number — so a plan whose counts are also given is worked out from those
    /// instead, which is finer. `remaining` is what is *left*, so the spend is
    /// the difference; `currentValue` is the spend directly and wins when both
    /// are present, since it is the one the service is counting up.
    private static func usedFraction(_ limit: Reply.Limit) -> Double? {
        // The counts first when they are there: `percentage` is a whole number
        // and these are finer. `remaining` is what is *left*, so the spend is
        // the difference; `currentValue` is the spend directly and wins when
        // both are present, being the one the service counts up.
        if let usage = limit.usage, usage > 0 {
            var used: Double?
            if let remaining = limit.remaining {
                used = max(usage - remaining, limit.currentValue ?? (usage - remaining))
            } else if let current = limit.currentValue {
                used = current
            }
            if let used { return min(max(min(used, usage) / usage * 100, 0), 100) }
        }

        // **Nil rather than zero.** A limit that arrives with no figure at all
        // is not a limit at 0% — it is a limit whose reading is missing, and
        // drawing a full green ring for an account that may be out of quota is
        // the one thing this app is not allowed to do.
        guard let percentage = limit.percentage else { return nil }
        return min(max(percentage, 0), 100)
    }

    struct Reply: Decodable, Sendable {
        /// The service's own verdict, separate from the HTTP status.
        let success: Bool?
        let code: Int?
        let msg: String?
        let data: Payload?

        struct Payload: Decodable, Sendable {
            let limits: [Limit]?
            /// The plan's name, under whichever of five keys this account's
            /// tier happens to use. Passed through verbatim when unfamiliar —
            /// an unknown name still beats no name.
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

        /// Numbers are read as `Double` rather than `Int` deliberately: a
        /// service that starts reporting `12.5` where it used to report `12`
        /// would otherwise fail the whole reply and blank the ring, when the
        /// figure is perfectly usable.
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

// MARK: - Usage statistics

extension ZaiUsageService {
    /// The account's own token history, from the statistics endpoint the
    /// console draws its charts from.
    ///
    /// **Better data than a transcript scan, and less of it.** It covers every
    /// machine the account is used on rather than this Mac alone — but it
    /// reports one token total per model per bucket, with no split between
    /// input, output and cache, so nothing here can be priced. The ledger it
    /// builds says so through `origin`, and the card drops its money column.
    ///
    /// Measured against `open.bigmodel.cn` on 2026-09-07. The server picks the
    /// granularity from the span — hourly up to about a week, daily beyond —
    /// and **refuses a span of 90 days** with a 500, so the window asked for
    /// has to stay inside what it will answer.
    static let historyDays = 30

    struct Statistics: Decodable, Sendable {
        struct Payload: Decodable, Sendable {
            /// Bucket labels, `yyyy-MM-dd HH:mm` when hourly and `yyyy-MM-dd`
            /// when daily. The server chooses; the label's own shape is what
            /// says which, so neither is assumed.
            let xTime: [String]?
            /// `Double`, not `Int`, for the reason `Reply.Limit` records: a
            /// service that starts reporting `12.5` where it reported `12`
            /// would otherwise fail the whole decode and blank the history,
            /// for a figure that is perfectly usable.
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

    /// What a history read **found out**, which is not the same question as
    /// what it found.
    ///
    /// An empty chart has several causes and the sentence printed under it is a
    /// claim about the user's account, so they cannot share a return value. A
    /// key that was never pasted means nothing was asked; a dropped connection
    /// means nothing came back; an account that has not been used inside the
    /// window is a complete, correct answer that happens to be empty. Saying
    /// any of those three in place of another is the app reporting something
    /// it did not witness.
    enum HistoryRead: Sendable {
        /// The service answered. The ledger may still be empty — that is a
        /// real answer about an account with no usage in the window.
        case answered(UsageLedger)
        /// No key stored, so nothing left this Mac.
        case notConfigured
        /// The account is switched off, so Pulse deliberately did not ask.
        case notAsked
        /// The request did not get through, or came back unreadable.
        case failed
    }

    func history() async -> HistoryRead {
        guard let key = enteredKey.flatMap({ $0.isEmpty ? nil : $0 }) ?? Self.storedKey(for: provider)
        else { return .notConfigured }

        let now = Date()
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

        // The envelope said success, so this **is** an answer. `ledger(from:)`
        // returns nil when the payload carries no usable rows, which for a
        // successful reply means an account with nothing spent in the window —
        // an empty ledger, not a failure to read one.
        return .answered(Self.ledger(from: payload) ?? .empty)
    }

    /// The span, in the shape the service wants: local wall-clock, no zone,
    /// seconds included, percent-encoded by `URLComponents`.
    /// **`host` has no default, deliberately.** It had one, and this call site
    /// omitted it: every history request went to `open.bigmodel.cn`, so a z.ai
    /// subscriber's bearer token was sent to the other company's server, which
    /// refused it — and the pane then said the account had never been used.
    /// The two storefronts being separate accounts is the whole reason there
    /// are two providers; sending one's credential to the other is the trap
    /// this file exists to avoid.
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

    /// Buckets into days, because the card is a day-by-day chart and the
    /// server may have answered in hours.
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

            // **The total series is preferred, and not required.** A reply
            // whose `tokensUsage` is missing or short while `modelDataList` is
            // populated used to throw the whole history away, having already
            // collected the per-model counts that would have answered.
            let total = index < totals.count ? Int(totals[index].rounded()) : fromModels
            if total > 0 { byDay[day, default: 0] += total }
        }

        guard !byDay.isEmpty else { return nil }

        // **Every day between the first and the last, including the empty
        // ones.** `DailyTokensChart` draws one equal-width bar per element and
        // no date axis, so a ledger of only the busy days is a chart that
        // reads as a calendar and isn't one — a fortnight off would look like
        // a weekend. The transcript path fills the same gaps for the same
        // reason.
        let calendar = Calendar.current
        guard let first = byDay.keys.min(), let last = byDay.keys.max() else { return nil }

        var days: [LedgerDay] = []
        var cursor = first
        while cursor <= last {
            days.append(
                LedgerDay(
                    date: cursor,
                    tokens: byDay[cursor] ?? 0,
                    // No cost, and no pretending: these tokens are counted and
                    // cannot be priced from what the service reports.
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
            // Rate-window spend is a transcript thing: it needs the moment
            // work happened, and a day bucket cannot answer it.
            slots: []
        )
    }

    /// `2026-08-31 14:00` and `2026-08-31` both land on the same day.
    static func day(from label: String) -> Date? {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter.date(from: String(label.prefix(10)))
    }
}
