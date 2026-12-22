// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CryptoKit
import Foundation

/// **A browser session, not a key.** Qoder publishes no usage API. The account
/// page (`/account/usage`) asks `GET /api/v2/me/usages/big_model_credits` with
/// the signed-in cookies, so that session is the credential, as for Ollama and
/// Xiaomi: Safari's store needs Full Disk Access, Chromium's asks for keychain
/// permission once.
///
/// **Two sites, two accounts.** `qoder.com` and `qoder.com.cn` are separate
/// sign-ins; a session for one is never sent to the other. The site is a
/// setting (`AppSettings.qoderSite`) and only that host's cookies are read.
///
/// **Not the IDE's own figures.** The app exposes a cached credit reading over
/// a local socket, but other monitors found it disagreeing with the billing
/// page for paid accounts.
///
/// Reply shape, from the account page's own request. Both spellings are
/// accepted per field: the mainland site's reply mixes them (`nextResetAt`
/// beside `total_quota`), and other readers recorded all-camelCase:
///
/// ```json
/// { "quotaKey": "big_model_credits", "status": "active",
///   "nextResetAt": "2024-09-01T00:00:00Z",
///   "totalQuota":  { "quotaSummary": { "usedValue": 125, "limitValue": 500,
///                    "remainingValue": 375, "usagePercentage": 25, "unit": "credit" } },
///   "sharedQuota": { "quotaSummary": { … } } }
/// ```
///
/// `totalQuota` is the plan plus any resource pack; `sharedQuota` is a team's
/// pool, only on a team plan. They are **two rings, never one sum**: a spent
/// personal allowance plus an untouched team pool would read as "plenty left".
enum QoderSite: String, CaseIterable, Codable, Sendable {
    case international
    case china

    var host: String {
        switch self {
        case .international: "qoder.com"
        case .china: "qoder.com.cn"
        }
    }

    var origin: String { "https://\(host)" }

    var usageURL: URL { URL(string: "\(origin)/api/v2/me/usages/big_model_credits")! }

    /// One page of the account's usage records, newest first, as the detail
    /// table asks (issue #88). **No `userId`:** the session says whose.
    func historiesURL(page: Int, from: Date, to: Date) -> URL? {
        var components = URLComponents(string: "\(origin)/api/v1/me/usages/big_model_credits/histories")
        components?.queryItems = [
            .init(name: "page", value: String(page)),
            .init(name: "page_size", value: String(Self.historyPageSize)),
            .init(name: "start_time", value: String(Int(from.timeIntervalSince1970 * 1_000))),
            .init(name: "end_time", value: String(Int(to.timeIntervalSince1970 * 1_000))),
            .init(name: "order_by", value: "begin_at"),
            .init(name: "order", value: "-1"),
        ]
        return components?.url
    }

    /// The page asks 100; the route takes 500.
    static let historyPageSize = 500

    /// Also the page that makes this request, so the `Referer` is true.
    var accountPage: URL { URL(string: "\(origin)/account/usage")! }
}

enum QoderError: Error, Equatable {
    case missingCookie
    case invalidCookie
    /// The session is there and Qoder refused it. Separate from `missingCookie`:
    /// "set this up" versus "do it again".
    case sessionExpired
    case unreadableReply
    case rateLimited
    case serverError
    case unreachable
}

/// Which of a Qoder host's cookies are forwarded.
///
/// **A deny list, where Ollama and Xiaomi keep an allow list.** Qoder's
/// session cookie has no published name, so this keeps what the host set and
/// drops analytics cookies. What is kept never leaves for any other host.
enum QoderCookie {
    /// Prefixes of third-party analytics and advertising cookies.
    ///
    /// **Alibaba's own are kept** (`cna`, `isg`, `tfstk` and the like): they
    /// look like tracking, but the family carries the bot screening, and
    /// dropping one gets a working session refused.
    static let analytics = [
        "_ga", "_gid", "_gat", "_gcl", "_fbp", "_fbc", "_clck", "_clsk", "_hj",
        "_uet", "_tt_", "_ttp", "ajs_", "amp_", "mp_", "hm_", "hmaccount",
        "intercom-", "__stripe", "_rdt", "_pin",
    ]

    /// Takes a browser store's cookies *or* a pasted header, so the `Cookie:`
    /// prefix is tolerated and each value checked: a value with a newline would
    /// be a header injection.
    static func normalize(_ input: String) throws -> String {
        guard !input.unicodeScalars.contains(where: { $0.value < 32 || $0.value > 126 }) else {
            throw QoderError.invalidCookie
        }
        var header = input.trimmingCharacters(in: .whitespaces)
        if header.lowercased().hasPrefix("cookie:") {
            header = String(header.dropFirst(7)).trimmingCharacters(in: .whitespaces)
        }
        guard !header.isEmpty else { throw QoderError.missingCookie }
        guard header.utf8.count <= 32_768 else { throw QoderError.invalidCookie }

        var kept: [String] = []
        var seen = Set<String>()
        for pair in header.split(separator: ";") {
            let parts = pair.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
            guard parts.count == 2 else { continue }
            let name = parts[0].trimmingCharacters(in: .whitespaces)
            let value = parts[1].trimmingCharacters(in: .whitespaces)
            guard !name.isEmpty, !value.isEmpty else { continue }
            let lowered = name.lowercased()
            guard !analytics.contains(where: { lowered.hasPrefix($0) }) else { continue }
            // A cookie this cannot pass on unaltered is dropped, not fatal.
            guard !value.contains(" "), !value.contains("\\"), !name.contains(" ") else { continue }
            // Host-only and domain rows for one name are normal; the first
            // wins. See `OllamaSessionCookie.normalize`.
            guard seen.insert(name).inserted else { continue }
            kept.append("\(name)=\(value)")
        }
        guard !kept.isEmpty else { throw QoderError.invalidCookie }
        return kept.joined(separator: "; ")
    }
}

struct QoderSnapshot: Equatable, Sendable {
    struct Pool: Equatable, Sendable {
        let used: Double
        let limit: Double
        /// Qoder's own remainder. Not recomputed: zero read from silence would
        /// mark a pool spent.
        let remaining: Double?
    }

    let personal: Pool
    /// Nil off a team plan, and for an empty placeholder pool.
    let shared: Pool?
    let resetsAt: Date?

    /// A part of the personal total with its own end date (on the one reply
    /// seen, a 100-credit bonus pack). A plan's entry carries `expires_at: 0`.
    struct Pack: Equatable, Sendable {
        let remaining: Double
        let expiresAt: Date
    }

    var packs: [Pack] = []

    /// One of the three things `totalQuota` adds up: plan credits, a resource
    /// pack, credits tied to one model family.
    struct Part: Equatable, Sendable {
        let pool: Pool
        var packs: [Pack] = []
    }

    /// Nil when absent or unreadable; never costs the total its reading.
    var plan: Part?
    var resourcePack: Part?
    var dedicated: Part?
}

/// The last 31 local days from the account's records
/// (`QoderClient.fetchCreditDays`, issue #88). Two figures a day because Qoder
/// keeps two: cost before discounts and free allowances, and what was deducted
/// (1,341 and 51 for the same week on the reporter's account).
struct QoderCreditDays: Equatable, Sendable {
    static let span = 31

    struct Day: Equatable, Sendable {
        let date: Date
        let used: Double
        let charged: Double
    }

    /// Quiet days are zero: the records cover the whole window.
    let days: [Day]

    /// `begin_at` decides the day, in the reader's calendar. A record from
    /// before `from` (returned for overlapping the window) is not counted.
    init(records: [QoderClient.HistoryReply.Record], from: Date, now: Date = ProviderInputs.current.now(),
         calendar: Calendar = .current) {
        var used: [Date: Double] = [:]
        var charged: [Date: Double] = [:]
        for record in records where record.beginAt >= from {
            let day = calendar.startOfDay(for: record.beginAt)
            used[day, default: 0] += record.originalCredits
            charged[day, default: 0] += record.credits
        }
        var days: [Day] = []
        var cursor = calendar.startOfDay(for: from)
        let today = calendar.startOfDay(for: now)
        while cursor <= today {
            days.append(Day(date: cursor, used: used[cursor] ?? 0, charged: charged[cursor] ?? 0))
            guard let next = calendar.date(byAdding: .day, value: 1, to: cursor) else { break }
            cursor = calendar.startOfDay(for: next)
        }
        self.days = days
    }

    func total(overLast count: Int) -> (used: Double, charged: Double) {
        days.suffix(count).reduce((0, 0)) { ($0.0 + $1.used, $0.1 + $1.charged) }
    }
}

/// Read-only adapter, kept apart so parsing is testable without a session.
struct QoderClient: Sendable {
    /// Optional only as a test seam: production resolves the shared session at
    /// request time so a proxy change cannot leave a stale one.
    var session: URLSession?

    func fetch(cookie: String, site: QoderSite) async throws -> QoderSnapshot {
        let header = try QoderCookie.normalize(cookie)
        let request = Self.request(site.usageURL, header: header, site: site)

        let data: Data
        let response: URLResponse
        do {
            // **Redirects are not followed**: URLSession would send the
            // hand-written `Cookie` header on to wherever a 3xx pointed.
            (data, response) = try await (session ?? NetworkSession.shared)
                .recordedData(for: request, delegate: NoRedirects())
        } catch {
            throw QoderError.unreachable
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: return try Self.parse(data)
        // A signed-out page redirects the API call to sign-in; that 3xx means
        // the session is gone.
        case .some(300..<400), 401, 403: throw QoderError.sessionExpired
        case 429: throw QoderError.rateLimited
        case .some(500...599): throw QoderError.serverError
        default: throw QoderError.unreadableReply
        }
    }

    static func request(_ url: URL, header: String, site: QoderSite) -> URLRequest {
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = 15
        request.setValue(header, forHTTPHeaderField: "Cookie")
        request.setValue("application/json, text/plain, */*", forHTTPHeaderField: "Accept")
        request.setValue(site.origin, forHTTPHeaderField: "Origin")
        request.setValue(site.accountPage.absoluteString, forHTTPHeaderField: "Referer")
        // What the page's own request carries. `Bx-V` belongs to Alibaba's bot
        // screening, which turns away requests that do not look like the page.
        // A web session gets a web client's agent, as in `ClaudeDesktopSession`.
        request.setValue("XMLHttpRequest", forHTTPHeaderField: "X-Requested-With")
        request.setValue("2.5.35", forHTTPHeaderField: "Bx-V")
        request.setValue(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 "
                + "(KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36",
            forHTTPHeaderField: "User-Agent"
        )
        return request
    }

    /// **The records, not the account page's chart.** Its daily route leaves
    /// the current day at zero until the next day, and its figure is
    /// consumption before discounts under the name of what was charged
    /// (measured by the issue's reporter).
    ///
    /// **Nil unless the whole window closed**: a failed page, a body of another
    /// shape, a record with no start or credit figure, or paging still pointing
    /// on at `historyPageLimit`. A partial sum would read as a quiet month. No
    /// records at all is a month of zeroes.
    func fetchCreditDays(cookie: String, site: QoderSite, now: Date = ProviderInputs.current.now(),
                         calendar: Calendar = .current) async -> QoderCreditDays? {
        guard let header = try? QoderCookie.normalize(cookie),
              let from = calendar.date(byAdding: .day, value: -(QoderCreditDays.span - 1),
                                       to: calendar.startOfDay(for: now))
        else { return nil }
        var records: [HistoryReply.Record] = []
        var page = 1
        for _ in 0..<Self.historyPageLimit {
            guard !Task.isCancelled, let url = site.historiesURL(page: page, from: from, to: now),
                  let (data, response) = try? await (session ?? NetworkSession.shared)
                    .recordedData(for: Self.request(url, header: header, site: site), delegate: NoRedirects()),
                  (response as? HTTPURLResponse)?.statusCode == 200,
                  let reply = try? JSONDecoder().decode(HistoryReply.self, from: data)
            else { return nil }
            records += reply.records
            switch reply.pageResult.following(after: page) {
            case .last:
                let result = QoderCreditDays(records: records, from: from, now: now, calendar: calendar)
                let total = result.total(overLast: QoderCreditDays.span)
                // The chart uses integer hundredths of credits. Check the sum,
                // since individually finite records can overflow together.
                guard Int(exactly: (total.used * 100).rounded()) != nil,
                      Int(exactly: total.charged.rounded()) != nil else { return nil }
                return result
            case .next(let later): page = later
            case .unreadable: return nil
            }
        }
        return nil
    }

    /// 3,000 records, four times the busiest month seen (about 700). Past it
    /// the sum would be a sample, so the read ends.
    static let historyPageLimit = 6

    /// `original_credits` is the cost before any discount or free allowance;
    /// `credits` is what Qoder deducted (zero for an unbilled record).
    /// `begin_at` places the record; `time` repeats it and `finish_at` is not read.
    struct HistoryReply: Decodable {
        struct Record: Decodable, Equatable {
            let beginAt: Date
            let credits: Double
            let originalCredits: Double

            init(beginAt: Date, credits: Double, originalCredits: Double) {
                self.beginAt = beginAt
                self.credits = credits
                self.originalCredits = originalCredits
            }

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: AnyKey.self)
                // Leaving such a record out would make the total partial, so
                // the read fails.
                guard let beginAt = container.date("beginAt") ?? container.date("begin_at"),
                      let credits = (try? container.decodeIfPresent(Double.self, forKey: .init(stringValue: "credits"))) ?? nil,
                      let original = (try? container.either(Double.self, "originalCredits", "original_credits")) ?? nil,
                      credits.isFinite, credits >= 0, original.isFinite, original >= 0
                else { throw QoderError.unreadableReply }
                self.init(beginAt: beginAt, credits: credits, originalCredits: original)
            }
        }

        enum Following: Equatable {
            case last
            case next(Int)
            case unreadable
        }

        struct PageResult: Decodable, Equatable {
            let nextPage: Int?
            let lastPage: Int?

            init(nextPage: Int?, lastPage: Int?) {
                self.nextPage = nextPage
                self.lastPage = lastPage
            }

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: AnyKey.self)
                nextPage = (try? container.either(Int.self, "nextPage", "next_page")) ?? nil
                lastPage = (try? container.either(Int.self, "lastPage", "last_page")) ?? nil
            }

            func following(after page: Int) -> Following {
                guard let nextPage, nextPage > 0 else { return .last }
                if let lastPage, page >= lastPage { return .last }
                guard nextPage > page else { return .unreadable }
                if let lastPage, nextPage > lastPage { return .unreadable }
                return .next(nextPage)
            }
        }

        let records: [Record]
        let pageResult: PageResult

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: AnyKey.self)
            // **The paging says the window closed.** The route sends
            // `page_result` even for an empty window, so a reply without it or
            // `data` is not an empty week.
            guard let records = try container.decodeIfPresent([Record].self, forKey: .init(stringValue: "data")),
                  let result = (try? container.either(PageResult.self, "pageResult", "page_result")) ?? nil
            else { throw QoderError.unreadableReply }
            self.records = records
            pageResult = result
        }
    }

    static func parse(_ data: Data) throws -> QoderSnapshot {
        guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
            throw QoderError.unreadableReply
        }
        guard let personal = reply.totalQuota?.quotaSummary.flatMap(Self.pool) else {
            throw QoderError.unreadableReply
        }
        let shared: QoderSnapshot.Pool?
        if let container = reply.sharedQuota {
            // An unreadable pool is not proof that no allowance remains; only a
            // valid zero pool is omitted.
            guard let pool = container.quotaSummary.flatMap(Self.pool) else {
                throw QoderError.unreadableReply
            }
            shared = pool.limit > 0 ? pool : nil
        } else {
            shared = nil
        }
        return QoderSnapshot(personal: personal, shared: shared, resetsAt: reply.nextResetAt,
                             packs: Self.packs(reply.totalQuota),
                             plan: Self.part(reply.planQuota),
                             resourcePack: Self.part(reply.resourcePackageQuota),
                             dedicated: Self.part(reply.dedicatedResourcePackageQuota))
    }

    private static func packs(_ container: Reply.Container?) -> [QoderSnapshot.Pack] {
        (container?.quotaDetail ?? []).compactMap { detail -> QoderSnapshot.Pack? in
            guard detail.isActive != false, let remaining = detail.remainingValue,
                  remaining.isFinite, remaining > 0, let expiresAt = detail.expiresAt
            else { return nil }
            return .init(remaining: remaining, expiresAt: expiresAt)
        }
    }

    private static func part(_ container: Reply.Container?) -> QoderSnapshot.Part? {
        guard let pool = container?.quotaSummary.flatMap(Self.pool) else { return nil }
        return .init(pool: pool, packs: packs(container))
    }

    /// Negative figures are refused rather than clamped.
    private static func pool(_ summary: Reply.Summary) -> QoderSnapshot.Pool? {
        guard let used = summary.usedValue, let limit = summary.limitValue,
              used.isFinite, limit.isFinite, used >= 0, limit >= 0
        else { return nil }
        let remaining = summary.remainingValue.flatMap { $0.isFinite && $0 >= 0 ? $0 : nil }
        return .init(used: used, limit: limit, remaining: remaining)
    }

    struct Reply: Decodable {
        let totalQuota: Container?
        let sharedQuota: Container?
        let nextResetAt: Date?
        let planQuota: Container?
        let resourcePackageQuota: Container?
        let dedicatedResourcePackageQuota: Container?

        struct Container: Decodable {
            let quotaSummary: Summary?
            /// Read for end dates only, and **never allowed to cost the
            /// summary**: an unreadable entry is left out.
            let quotaDetail: [Detail]?

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: AnyKey.self)
                quotaSummary = try container.either(Summary.self, "quotaSummary", "quota_summary")
                quotaDetail = (try? container.either([Detail].self, "quotaDetail", "quota_detail")) ?? nil
            }
        }

        struct Detail: Decodable {
            let remainingValue: Double?
            let expiresAt: Date?
            let isActive: Bool?

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: AnyKey.self)
                remainingValue = (try? container.either(Double.self, "remainingValue", "remaining_value")) ?? nil
                expiresAt = container.date("expiresAt") ?? container.date("expires_at")
                isActive = (try? container.either(Bool.self, "isActive", "is_active")) ?? nil
            }
        }

        struct Summary: Decodable {
            let usedValue: Double?
            let limitValue: Double?
            let remainingValue: Double?

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: AnyKey.self)
                usedValue = try container.either(Double.self, "usedValue", "used_value")
                limitValue = try container.either(Double.self, "limitValue", "limit_value")
                remainingValue = try container.either(Double.self, "remainingValue", "remaining_value")
            }
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: AnyKey.self)
            totalQuota = try container.either(Container.self, "totalQuota", "total_quota")
            sharedQuota = try container.either(Container.self, "sharedQuota", "shared_quota")
            nextResetAt = container.date("nextResetAt") ?? container.date("next_reset_at")
            planQuota = (try? container.either(Container.self, "planQuota", "plan_quota")) ?? nil
            resourcePackageQuota = (try? container.either(
                Container.self, "resourcePackageQuota", "resource_package_quota")) ?? nil
            dedicatedResourcePackageQuota = (try? container.either(
                Container.self, "dedicatedResourcePackageQuota", "dedicated_resource_package_quota")) ?? nil
        }
    }

    struct AnyKey: CodingKey {
        let stringValue: String
        var intValue: Int? { nil }
        init(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { nil }
    }
}

private extension KeyedDecodingContainer where Key == QoderClient.AnyKey {
    /// The camelCase key, else the snake_case one.
    func either<T: Decodable>(_ type: T.Type, _ camel: String, _ snake: String) throws -> T? {
        try decodeIfPresent(type, forKey: .init(stringValue: camel))
            ?? decodeIfPresent(type, forKey: .init(stringValue: snake))
    }

    /// ISO 8601 text or a Unix stamp in seconds or milliseconds. **Zero and
    /// garbage are no date**: a 1970 reset is a countdown that already ran out.
    func date(_ name: String) -> Date? {
        let key = Key(stringValue: name)
        if let text = try? decodeIfPresent(String.self, forKey: key) {
            let formatter = ISO8601DateFormatter()
            if let date = formatter.date(from: text) { return date }
            formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            return formatter.date(from: text)
        }
        guard let stamp = try? decodeIfPresent(Double.self, forKey: key),
              stamp.isFinite, stamp > 0 else { return nil }
        return Date(timeIntervalSince1970: stamp > 10_000_000_000 ? stamp / 1000 : stamp)
    }
}

struct QoderUsageService: Sendable {
    let cookie: String?
    let site: QoderSite
    var showsParts = false
    var client = QoderClient()

    func fetch() async -> ProviderUsage {
        var usage = await read()
        usage.sourceScope = Self.scope(site: site, cookie: cookie)
        return usage
    }

    /// For the cache: a reading for `qoder.com` must not stand in when
    /// `qoder.com.cn` fails, nor one for a replaced session. The session is
    /// named by its SHA-256, never by itself. Nil without one.
    static func scope(site: QoderSite, cookie: String?) -> UsageScope? {
        guard let cookie, !cookie.isEmpty else { return nil }
        let fingerprint = SHA256.hash(data: Data(cookie.utf8)).map { String(format: "%02x", $0) }.joined()
        return UsageScope(route: .webSession, organization: site.host, identity: fingerprint)
    }

    private func read() async -> ProviderUsage {
        guard let cookie, !cookie.isEmpty else {
            return .unavailable(.qoder, reason: .qoderSessionMissing)
        }
        do {
            let snapshot = try await client.fetch(cookie: cookie, site: site)
            let now = ProviderInputs.current.now()
            let windows = Self.windows(from: snapshot, at: now, showsParts: showsParts)
            guard !windows.isEmpty else { return .unavailable(.qoder, reason: .qoderNoCredits) }
            return .init(account: AccountKey(.qoder),
                         windows: windows,
                         observedAt: now,
                         state: .live,
                         plan: nil,
                         creditBalance: nil)
        } catch let error as QoderError {
            let reason: ProviderUsage.Unavailability = switch error {
            case .missingCookie, .invalidCookie: .qoderSessionMissing
            case .sessionExpired: .qoderSessionExpired
            case .rateLimited: .rateLimited
            case .serverError: .serverError
            case .unreadableReply: .unreadableReply
            case .unreachable: .unreachable
            }
            return .unavailable(.qoder, reason: reason)
        } catch {
            return .unavailable(.qoder, reason: .unreachable)
        }
    }

    /// The fraction is `usedValue` over `limitValue`, not the whole-number
    /// `usagePercentage`, so the panel does not round a rounding. A pool with a
    /// limit of zero is **not drawn**: a 100% ring would say something was
    /// spent that was never granted.
    ///
    /// **A reset already behind `now` is no reset.** A mainland trial account
    /// answered with a `nextResetAt` a month in the past beside 586 spendable
    /// credits (issue #59). Passed on, it marks the ring as reset, the cache
    /// drops it as expired and a complete reading becomes "no limits
    /// reported". The ring is drawn without a date.
    ///
    /// **The parts, when asked for, follow the total and never replace it.**
    /// They are the same credits counted again, so they are drawn only when two
    /// or more have an allowance. Each takes its own detail list's end dates;
    /// only the plan's is a reset (`nextResetAt`), a pack only lapses.
    static func windows(from snapshot: QoderSnapshot, at now: Date,
                        showsParts: Bool = false) -> [UsageWindow] {
        var windows: [UsageWindow] = []
        let resetsAt = snapshot.resetsAt.flatMap { $0 > now ? $0 : nil }
        if var window = window(snapshot.personal, id: "qoder.credits", kind: .credits,
                               resetsAt: resetsAt) {
            window.nextExpiry = nextExpiry(of: snapshot.packs, at: now, remaining: snapshot.personal.remaining)
            windows.append(window)
        }
        if showsParts, !windows.isEmpty {
            let parts: [(QoderSnapshot.Part?, String, UsageWindow.Kind, Date?)] = [
                (snapshot.plan, "qoder.plan", .planCredits, resetsAt),
                (snapshot.resourcePack, "qoder.pack", .topUp, nil),
                (snapshot.dedicated, "qoder.dedicated", .dedicatedCredits, nil),
            ]
            let drawn = parts.compactMap { part, id, kind, resetsAt -> UsageWindow? in
                guard let part, var window = window(part.pool, id: id, kind: kind, resetsAt: resetsAt)
                else { return nil }
                window.nextExpiry = nextExpiry(of: part.packs, at: now, remaining: part.pool.remaining)
                return window
            }
            if drawn.count > 1 {
                // **Each part says its own expiry; the total no longer does**,
                // or it repeated a part's line word for word (issue #76).
                windows[0].nextExpiry = nil
                windows += drawn
            }
        }
        // The stated reset is the account's; the reply does not say the
        // team's pool turns over the same day.
        if let shared = snapshot.shared,
           let window = window(shared, id: "qoder.shared", kind: .sharedCredits, resetsAt: nil) {
            windows.append(window)
        }
        return windows
    }

    /// By `UsageWindow.Expiry.soonest`'s rule. `remaining` is the row's left,
    /// so a lapse that is all of it is worded as such.
    static func nextExpiry(of packs: [QoderSnapshot.Pack], at now: Date, remaining: Double? = nil,
                           calendar: Calendar = ProviderInputs.current.calendar()) -> UsageWindow.Expiry? {
        guard var expiry = UsageWindow.Expiry.soonest(of: packs.map { ($0.remaining, $0.expiresAt) },
                                                      after: now, calendar: calendar)
        else { return nil }
        if let remaining { expiry.coversRemainder = (expiry.totalAmount ?? expiry.amount) >= remaining }
        return expiry
    }

    private static func window(_ pool: QoderSnapshot.Pool, id: String, kind: UsageWindow.Kind,
                               resetsAt: Date?) -> UsageWindow? {
        guard pool.limit > 0 else { return nil }
        return UsageWindow(
            id: id,
            kind: kind,
            scope: nil,
            usedFraction: min(max(pool.used / pool.limit, 0), 1),
            // Thirty days is a **sort key, not a reported length**: Qoder never
            // states the period (a trial runs a fortnight), so `reportsLength`
            // is false and the clock arc and forecast leave it alone.
            windowSeconds: 30 * 86_400,
            resetsAt: resetsAt,
            reportsLength: false,
            isExhausted: pool.remaining.map { $0 <= 0 } ?? (pool.used >= pool.limit),
            amounts: UsageWindow.Amounts(used: pool.used, remaining: pool.remaining, limit: pool.limit))
    }
}
