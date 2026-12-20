// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Xiaomi's MiMo open platform, read through the console's own endpoints.
///
/// **A browser session, not a key.** API keys do not answer the console's
/// account routes; plan and balance sit behind the `api-platform_serviceToken`
/// cookie. So the credential is a session, as Ollama's: Safari needs Full Disk
/// Access, Chromium asks for keychain permission once.
///
/// **The ring is the Coding Plan, not the balance.** A monthly token allowance
/// has a denominator; the prepaid cash balance does not, so it rides along as
/// money on the card (as Command Code's). An account with no plan is not a
/// fault; it buys tokens by the yuan.
enum XiaomiMiMoError: Error, Equatable {
    case missingCookie
    case invalidCookie
    /// Separate from `missingCookie`: "set this up" versus "do it again".
    case sessionExpired
    case noPlan
    case unreadableReply(String)
    case rateLimited
    case serverError
    /// Distinct from `unreadableReply`, where something did come back.
    case unreachable
}

struct XiaomiMiMoSnapshot: Equatable, Sendable {
    /// Nil with no plan running: a real state, not a failed read.
    struct Plan: Equatable, Sendable {
        let used: Int
        let limit: Int
        let periodEnd: Date?
        let code: String?
    }

    let plan: Plan?
    let balance: Double?
    let currency: String?
}

/// Only these are kept: forwarding everything would leak whatever the site adds next.
enum XiaomiMiMoCookie {
    static let required = ["api-platform_serviceToken", "userId"]
    /// Carried, not required: the endpoints work without them.
    static let optional = ["api-platform_ph", "api-platform_slh"]

    /// Nil unless both required names are present. Takes a browser store's
    /// cookies *or* a pasted header, so the `Cookie:` prefix is tolerated and
    /// values checked: a newline would be a header injection.
    static func normalize(_ input: String) throws -> String {
        guard !input.unicodeScalars.contains(where: { $0.value < 32 || $0.value > 126 }) else {
            throw XiaomiMiMoError.invalidCookie
        }
        var header = input.trimmingCharacters(in: .whitespaces)
        if header.lowercased().hasPrefix("cookie:") {
            header = String(header.dropFirst(7)).trimmingCharacters(in: .whitespaces)
        }
        guard !header.isEmpty else { throw XiaomiMiMoError.missingCookie }
        guard header.utf8.count <= 32_768 else { throw XiaomiMiMoError.invalidCookie }

        let wanted = Set(required + optional)
        var kept: [String] = []
        var seen = Set<String>()
        for pair in header.split(separator: ";") {
            let parts = pair.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
            guard parts.count == 2 else { continue }
            let name = parts[0].trimmingCharacters(in: .whitespaces)
            let value = parts[1].trimmingCharacters(in: .whitespaces)
            guard wanted.contains(name) else { continue }
            guard !value.isEmpty, !value.contains("\""), !value.contains("\\"),
                  !value.contains(" ") else {
                throw XiaomiMiMoError.invalidCookie
            }
            // Host-only and domain rows for one name are normal; the first wins.
            // Throwing would discard the whole browser. See
            // `OllamaSessionCookie.normalize`.
            guard seen.insert(name).inserted else { continue }
            kept.append("\(name)=\(value)")
        }
        guard required.allSatisfy({ seen.contains($0) }) else {
            throw XiaomiMiMoError.invalidCookie
        }
        return kept.joined(separator: "; ")
    }
}

/// Read-only adapter, kept apart so envelope and parsing are testable without a session.
struct XiaomiMiMoClient: Sendable {
    static let host = "platform.xiaomimimo.com"
    static let base = URL(string: "https://platform.xiaomimimo.com/api/v1")!
    /// Also the page the console fetches from, so the `Referer` is true.
    static let consoleURL = URL(string: "https://platform.xiaomimimo.com/#/console/balance")!

    /// Optional only as a test seam: production resolves the shared session at
    /// request time so a proxy change cannot leave a stale one.
    var session: URLSession?

    func fetch(cookie: String) async throws -> XiaomiMiMoSnapshot {
        let header = try XiaomiMiMoCookie.normalize(cookie)

        // The plan failing fails the call; a silent balance route costs only
        // that line.
        //
        // **What each route threw is kept**: `try?` turned a 401, 429 and 500
        // alike into nils and "the reply could not be read", hiding that the
        // session needs signing in again.
        async let planDetail = outcome(of: "tokenPlan/detail", cookie: header)
        async let planUsage = outcome(of: "tokenPlan/usage", cookie: header)
        async let balance = outcome(of: "balance", cookie: header)

        let routes = await [planDetail, planUsage, balance]
        let detailData = try? routes[0].get()
        let usageData = try? routes[1].get()
        let balanceData = try? routes[2].get()

        // One expired session shows on all routes; no extra request to ask.
        for data in [detailData, usageData, balanceData].compactMap({ $0 }) {
            if let refusal = Self.refusal(in: data) { throw refusal }
        }

        // Report the worst of what the routes said: a session problem
        // outranks a timeout.
        if detailData == nil, usageData == nil, balanceData == nil {
            throw Self.worst(of: routes)
        }

        // **A plan route that did not answer is not an account without a
        // plan** (#82): otherwise a timeout beside an answering balance turns a
        // Coding Plan subscriber into pay-as-you-go for a refresh.
        let plan = Self.parsePlan(detail: detailData, usage: usageData)
        if plan == nil, !Self.saysNoPlan(detail: detailData, usage: usageData) {
            throw usageData == nil ? Self.worst(of: [routes[0], routes[1]]) : Self.planFailure(usage: usageData)
        }

        let money = balanceData.flatMap { try? Self.parseBalance($0) }
        return XiaomiMiMoSnapshot(
            plan: plan,
            balance: money?.amount,
            currency: money?.currency)
    }

    private func outcome(of path: String, cookie: String) async -> Result<Data, XiaomiMiMoError> {
        do {
            return .success(try await get(path, cookie: cookie))
        } catch let error as XiaomiMiMoError {
            return .failure(error)
        } catch is CancellationError {
            return .failure(.unreachable)
        } catch {
            // Transport failure. **Not `unreadableReply`**: `ConnectionRemedy`
            // offers Setup help for that and Retry for this.
            return .failure(.unreachable)
        }
    }

    /// A refused login outranks a timeout.
    private static func worst(of routes: [Result<Data, XiaomiMiMoError>]) -> XiaomiMiMoError {
        let failures = routes.compactMap { route -> XiaomiMiMoError? in
            guard case .failure(let error) = route else { return nil }
            return error
        }
        let rank: (XiaomiMiMoError) -> Int = { error in
            switch error {
            case .sessionExpired, .missingCookie, .invalidCookie: 3
            case .rateLimited, .serverError: 2
            case .unreachable: 1
            case .noPlan, .unreadableReply: 0
            }
        }
        return failures.max { rank($0) < rank($1) } ?? .unreachable
    }

    private func get(_ path: String, cookie: String) async throws -> Data {
        var request = URLRequest(url: Self.base.appendingPathComponent(path))
        request.httpMethod = "GET"
        request.timeoutInterval = 15
        request.setValue("application/json, text/plain, */*", forHTTPHeaderField: "Accept")
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue("https://\(Self.host)", forHTTPHeaderField: "Origin")
        request.setValue(Self.consoleURL.absoluteString, forHTTPHeaderField: "Referer")

        // **Redirects are not followed**: URLSession would send the
        // hand-written `Cookie` header on to whatever host a 3xx named.
        let (data, response) = try await (session ?? NetworkSession.shared)
            .recordedData(for: request, delegate: NoRedirects())
        guard let http = response as? HTTPURLResponse else {
            throw XiaomiMiMoError.unreadableReply("no HTTP response")
        }
        switch http.statusCode {
        case 200: return data
        // An expired session redirects to login, so a 3xx is a sign-in problem.
        case 300..<400, 401: throw XiaomiMiMoError.sessionExpired
        case 403: throw XiaomiMiMoError.sessionExpired
        case 429: throw XiaomiMiMoError.rateLimited
        case 500...599: throw XiaomiMiMoError.serverError
        default: throw XiaomiMiMoError.unreadableReply("HTTP \(http.statusCode)")
        }
    }

    /// A refused session answers **HTTP 200** with a code in the body (the
    /// shape that had Zhipu report "the service returned an error"), so the
    /// body is read on every route.
    private static func refusal(in data: Data) -> XiaomiMiMoError? {
        guard let envelope = try? JSONDecoder().decode(Envelope.self, from: data) else { return nil }
        switch envelope.code {
        case 0: return nil
        case 401, 403: return .sessionExpired
        default: return nil
        }
    }

    /// Whether the plan routes **said** there is no current plan (code 0 and no
    /// allowance, or an expired plan). Anything else leaving `parsePlan` empty
    /// is a failure.
    static func saysNoPlan(detail: Data?, usage: Data?) -> Bool {
        let decoder = JSONDecoder()
        if let detail, let payload = try? decoder.decode(PlanDetail.self, from: detail),
           payload.code == 0, payload.data?.expired == true {
            return true
        }
        guard let usage, let payload = try? decoder.decode(PlanUsage.self, from: usage), payload.code == 0 else {
            return false
        }
        return (payload.data?.monthUsage?.items.first.map { $0.limit <= 0 }) ?? true
    }

    private static func planFailure(usage: Data?) -> XiaomiMiMoError {
        guard let usage, let envelope = try? JSONDecoder().decode(Envelope.self, from: usage) else {
            return .unreadableReply("plan usage did not decode")
        }
        return envelope.code == 0 ? .unreadableReply("plan usage carried no plan") : .serverError
    }

    static func parsePlan(detail: Data?, usage: Data?) -> XiaomiMiMoSnapshot.Plan? {
        let decoder = JSONDecoder()
        // **The envelope first, as `parseBalance`**: a non-zero `code` over HTTP
        // 200 is a failure; without this, `code` 500 with empty `items` read as
        // "no Coding Plan".
        let usagePayload = usage
            .flatMap { try? decoder.decode(PlanUsage.self, from: $0) }
            .flatMap { $0.code == 0 ? $0 : nil }
        // The plan's own allowance is the first item. Empty means no plan:
        // nil, not a zero ring that says "a full month left".
        guard let item = usagePayload?.data?.monthUsage?.items.first, item.limit > 0 else {
            return nil
        }

        let detailPayload = detail
            .flatMap { try? decoder.decode(PlanDetail.self, from: $0) }
            .flatMap { $0.code == 0 ? $0 : nil }?.data
        // An expired plan reports last month's numbers; not drawn.
        if detailPayload?.expired == true { return nil }

        return .init(used: item.used,
                     limit: item.limit,
                     periodEnd: detailPayload?.currentPeriodEnd.flatMap(Self.date(from:)),
                     code: detailPayload?.planCode)
    }

    static func parseBalance(_ data: Data) throws -> (amount: Double, currency: String)? {
        let payload = try JSONDecoder().decode(Balance.self, from: data)
        guard payload.code == 0, let body = payload.data,
              let amount = Double(body.balance) else { return nil }
        let currency = body.currency.trimmingCharacters(in: .whitespaces)
        guard !currency.isEmpty else { return nil }
        return (amount, currency)
    }

    /// UTC, not ISO-8601: `ISO8601DateFormatter` returns nil and the card loses its reset.
    static func date(from text: String) -> Date? {
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy-MM-dd HH:mm:ss"
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        return formatter.date(from: text)
    }

    private struct Envelope: Decodable { let code: Int }

    private struct PlanDetail: Decodable {
        let code: Int
        let data: Body?
        struct Body: Decodable {
            let planCode: String?
            let currentPeriodEnd: String?
            let expired: Bool?
        }
    }

    private struct PlanUsage: Decodable {
        let code: Int
        let data: Body?
        struct Body: Decodable { let monthUsage: Month? }
        struct Month: Decodable { let items: [Item] }
        struct Item: Decodable {
            let name: String?
            let used: Int
            let limit: Int
        }
    }

    private struct Balance: Decodable {
        let code: Int
        let data: Body?
        struct Body: Decodable {
            let balance: String
            let currency: String
        }
    }
}

struct XiaomiMiMoUsageService: Sendable {
    let cookie: String?
    var client = XiaomiMiMoClient()

    func fetch() async -> ProviderUsage {
        guard let cookie, !cookie.isEmpty else {
            return .unavailable(.xiaomiMiMo, reason: .xiaomiSessionMissing)
        }
        do {
            return Self.reading(from: try await client.fetch(cookie: cookie))
        } catch let error as XiaomiMiMoError {
            let reason: ProviderUsage.Unavailability = switch error {
            case .missingCookie, .invalidCookie: .xiaomiSessionMissing
            case .sessionExpired: .xiaomiSessionExpired
            case .noPlan: .xiaomiNoCodingPlan
            case .rateLimited: .rateLimited
            case .serverError: .serverError
            case .unreadableReply: .unreadableReply
            case .unreachable: .unreachable
            }
            return .unavailable(.xiaomiMiMo, reason: reason)
        } catch {
            return .unavailable(.xiaomiMiMo, reason: .unreachable)
        }
    }

    /// **An account with no plan is a prepaid balance, not a missing reading**
    /// (#82): money and no allowance, like an API account, so it gets a
    /// `BalanceRing` (through `UsageStore.ringed`): no denominator until one is
    /// chosen. With neither plan nor balance it says so, not 0%.
    static func reading(from snapshot: XiaomiMiMoSnapshot, at now: Date = ProviderInputs.current.now()) -> ProviderUsage {
        guard let plan = snapshot.plan else {
            guard let balance = snapshot.balance, let currency = snapshot.currency else {
                return .unavailable(.xiaomiMiMo, reason: .xiaomiNoCodingPlan)
            }
            return .init(account: AccountKey(.xiaomiMiMo),
                         windows: [],
                         observedAt: now,
                         state: .live,
                         plan: nil,
                         creditBalance: Self.money(snapshot),
                         creditRemaining: .init(amount: balance, currency: currency))
        }

        let window = UsageWindow(
            id: "xiaomi.plan",
            kind: .monthly,
            scope: nil,
            usedFraction: Double(plan.used) / Double(plan.limit),
            // Thirty days is a **sort key, not a reported length**: the platform
            // never states the period length, so `reportsLength` is false (as
            // Copilot's calendar month; see `UsageWindow.reportsLength`).
            windowSeconds: 30 * 86_400,
            resetsAt: plan.periodEnd,
            reportsLength: false,
            isExhausted: plan.used >= plan.limit)

        return .init(account: AccountKey(.xiaomiMiMo),
                     windows: [window],
                     observedAt: now,
                     state: .live,
                     plan: plan.code,
                     creditBalance: Self.money(snapshot))
    }

    /// Beside a plan it stays a display string, not a `creditRemaining` (the
    /// plan is the ring). Without a plan it is the reading (`reading(from:)`).
    private static func money(_ snapshot: XiaomiMiMoSnapshot) -> String? {
        guard let balance = snapshot.balance, let currency = snapshot.currency else { return nil }
        return Money.reported(balance, code: currency)
    }
}
