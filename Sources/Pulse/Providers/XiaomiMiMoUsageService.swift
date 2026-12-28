// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CryptoKit
import Foundation

/// Xiaomi's MiMo open platform, read through the console's own endpoints.
///
/// **A browser session, not a key.** API keys do not answer the console's
/// account routes; plan and balance sit behind the `mimo-mi-st_serviceToken`
/// cookie the console at `mimo.mi.com` sets. So the credential is a session, as
/// Ollama's: Safari needs Full Disk Access, Chromium asks for keychain
/// permission once.
///
/// **Every request is signed.** The console moved from
/// `platform.xiaomimimo.com` to `mimo.mi.com` (the old host now answers every
/// path with a 302), and the API refuses a bare cookie: it wants `X-Sign`
/// (HMAC-SHA256 over method, path, sorted query, body and timestamp),
/// `X-Timestamp` and `X-Key-Epoch`, keyed by the key from `/user/sign-key`.
/// The console's own frontend signs the same way; see `XiaomiMiMoSigner`.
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
    /// The names the console at `mimo.mi.com` sets. Before the move they were
    /// `api-platform_serviceToken` / `api-platform_ph` / `api-platform_slh` /
    /// `userId` on `platform.xiaomimimo.com`.
    static let required = ["mimo-mi-st_serviceToken"]
    /// Carried, not required: a browser sends them when present. Whether the
    /// API answers without `userId` is unverified, so its absence is left for
    /// the server to refuse.
    static let optional = ["mimo-mi-st_ph", "mimo-mi-st_slh", "userId"]
    /// `userId` is Xiaomi's account cookie, on `.mi.com` rather than the
    /// console's own host.
    static let shared = BrowserCookies.Shared(domain: "mi.com", names: ["userId"])

    /// Nil unless the required name is present. Takes a browser store's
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

/// The key `/user/sign-key` hands out: `X-Sign` is HMAC-SHA256 with it and
/// `X-Key-Epoch` names its epoch, so the server knows which key to check
/// against. Both numbers are seconds since 1970.
struct XiaomiMiMoSignKey: Equatable, Sendable {
    let key: String
    let epoch: Int
    let expiresAt: Date
}

/// Read-only adapter, kept apart so envelope and parsing are testable without a session.
struct XiaomiMiMoClient: Sendable {
    /// The console moved here from `platform.xiaomimimo.com`, which now answers
    /// every path with a 302 to this host.
    static let host = "mimo.mi.com"
    static let base = URL(string: "https://mimo.mi.com/platform/api/v1")!
    /// The site is served under `/platform`; the console strips this prefix
    /// from the path before signing (`Lh` in its own bundle).
    static let deploymentPrefix = "/platform"
    /// Also the page the console fetches from, so the `Referer` is true.
    static let consoleURL = URL(string: "https://mimo.mi.com/platform/console/plan-manage")!

    /// Optional only as a test seam: production resolves the shared session at
    /// request time so a proxy change cannot leave a stale one.
    var session: URLSession?

    func fetch(cookie: String) async throws -> XiaomiMiMoSnapshot {
        let header = try XiaomiMiMoCookie.normalize(cookie)
        let signer = XiaomiMiMoSigner(cookie: header, session: session ?? NetworkSession.shared)

        // The plan failing fails the call; a silent balance route costs only
        // that line.
        //
        // **What each route threw is kept**: `try?` turned a 401, 429 and 500
        // alike into nils and "the reply could not be read", hiding that the
        // session needs signing in again. The signer is shared: one sign key
        // serves all three routes, and one calibrated clock.
        async let planDetail = outcome(of: "tokenPlan/detail", signer: signer)
        async let planUsage = outcome(of: "tokenPlan/usage", signer: signer)
        async let balance = outcome(of: "balance", signer: signer)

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

    private func outcome(of path: String, signer: XiaomiMiMoSigner) async -> Result<Data, XiaomiMiMoError> {
        do {
            return .success(try await signedGet(path, signer: signer))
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

    /// A signed GET. A bad or missing signature comes back in the body —
    /// `SIGN_KEY_MISSING`, `SIGN_MISSING`, `SIGN_INVALID`, `TIMESTAMP_INVALID` —
    /// so the body is read before the status line, since the same refusal can
    /// arrive under a non-2xx. One retry re-reads the key or the clock, as the
    /// console's own client does.
    private func signedGet(_ path: String, signer: XiaomiMiMoSigner) async throws -> Data {
        let url = Self.base.appendingPathComponent(path)
        var attempts = 0
        while true {
            let (signed, key) = try await signer.headers(for: url)
            var request = URLRequest(url: url)
            request.httpMethod = "GET"
            request.timeoutInterval = 15
            request.setValue("application/json, text/plain, */*", forHTTPHeaderField: "Accept")
            request.setValue(signer.cookie, forHTTPHeaderField: "Cookie")
            request.setValue("https://\(Self.host)", forHTTPHeaderField: "Origin")
            request.setValue(Self.consoleURL.absoluteString, forHTTPHeaderField: "Referer")
            for (name, value) in signed { request.setValue(value, forHTTPHeaderField: name) }

            // **Redirects are not followed**: URLSession would send the
            // hand-written `Cookie` header on to whatever host a 3xx named.
            let (data, response) = try await signer.transport
                .recordedData(for: request, delegate: NoRedirects())
            guard let http = response as? HTTPURLResponse else {
                throw XiaomiMiMoError.unreadableReply("no HTTP response")
            }
            signer.note(serverTime: http.value(forHTTPHeaderField: "x-server-time"))

            if let refusal = Self.signRefusal(in: data) {
                // Refused again, or for good: not a sign-in problem, whatever
                // the status line says.
                guard attempts == 0, refusal != .signInvalid else {
                    throw XiaomiMiMoError.unreadableReply("request signature refused")
                }
                attempts += 1
                // For a timestamp, `note` just moved the clock onto the
                // server's.
                if refusal != .timestampInvalid { signer.invalidate(key) }
                continue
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
    }

    // MARK: Request signing

    /// The four refusals the console's API sends in the body when a signature
    /// is not accepted.
    enum SignRefusal: Equatable, Sendable {
        case keyMissing, signMissing, signInvalid, timestampInvalid
    }

    /// The console's own client checks `code`, then `message`, because the API
    /// answers either. Same order here. A numeric `code` is not one of these
    /// and must not keep the message from being read.
    static func signRefusal(in data: Data) -> SignRefusal? {
        struct Body: Decodable {
            let code: String?
            let message: String?

            enum CodingKeys: String, CodingKey { case code, message }

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: CodingKeys.self)
                code = try? container.decode(String.self, forKey: .code)
                message = try? container.decode(String.self, forKey: .message)
            }
        }
        guard let body = try? JSONDecoder().decode(Body.self, from: data) else { return nil }
        if let code = body.code {
            switch code {
            case "SIGN_KEY_MISSING": return .keyMissing
            case "SIGN_MISSING": return .signMissing
            case "SIGN_INVALID": return .signInvalid
            case "TIMESTAMP_INVALID": return .timestampInvalid
            default: break
            }
        }
        switch body.message?.trimmingCharacters(in: .whitespaces) ?? "" {
        case "签名密钥不存在或已过期": return .keyMissing
        case "缺少签名请求头": return .signMissing
        case "签名校验失败": return .signInvalid
        case "时间戳超出有效窗口": return .timestampInvalid
        default: return nil
        }
    }

    /// `[METHOD, path, sorted-query, body-hash, timestamp]` joined by newlines:
    /// what the console's bundle puts under `X-Sign`. The query is sorted as
    /// whole `name=value` items, and the body is hashed only when there is one.
    static func signingString(method: String, url: URL, body: String, timestamp: String) -> String {
        let bodyPart = body.isEmpty ? "" : sha256Hex(body)
        return [method.uppercased(), signedPath(url), sortedQuery(url), bodyPart, timestamp]
            .joined(separator: "\n")
    }

    /// The signature covers the path the API sees, without the site's
    /// `/platform` deployment prefix.
    static func signedPath(_ url: URL) -> String {
        let path = url.path
        if path == deploymentPrefix { return "/" }
        if path.hasPrefix(deploymentPrefix + "/") { return String(path.dropFirst(deploymentPrefix.count)) }
        return path
    }

    static func sortedQuery(_ url: URL) -> String {
        guard let query = URLComponents(url: url, resolvingAgainstBaseURL: false)?.percentEncodedQuery
        else { return "" }
        return query.split(separator: "&").map(String.init).filter { !$0.isEmpty }
            .sorted().joined(separator: "&")
    }

    static func signature(_ canonical: String, key: String) -> String {
        let mac = HMAC<SHA256>.authenticationCode(
            for: Data(canonical.utf8), using: SymmetricKey(data: Data(key.utf8)))
        return hex(mac)
    }

    static func sha256Hex(_ text: String) -> String {
        hex(SHA256.hash(data: Data(text.utf8)))
    }

    private static func hex<D: Sequence>(_ bytes: D) -> String where D.Element == UInt8 {
        bytes.map { String(format: "%02x", $0) }.joined()
    }

    /// The key. A refused session is read as on any other route, so also from
    /// the body of an HTTP 200.
    static func loadSignKey(
        cookie: String, session: URLSession
    ) async throws -> (key: XiaomiMiMoSignKey, serverTime: String?) {
        var request = URLRequest(url: base.appendingPathComponent("user/sign-key"))
        request.httpMethod = "GET"
        request.timeoutInterval = 15
        request.setValue("application/json, text/plain, */*", forHTTPHeaderField: "Accept")
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue("https://\(host)", forHTTPHeaderField: "Origin")
        request.setValue(consoleURL.absoluteString, forHTTPHeaderField: "Referer")
        let (data, response) = try await session.recordedData(for: request, delegate: NoRedirects())
        guard let http = response as? HTTPURLResponse else {
            throw XiaomiMiMoError.unreadableReply("no HTTP response")
        }
        switch http.statusCode {
        case 200: break
        case 300..<400, 401, 403: throw XiaomiMiMoError.sessionExpired
        case 429: throw XiaomiMiMoError.rateLimited
        case 500...599: throw XiaomiMiMoError.serverError
        default: throw XiaomiMiMoError.unreadableReply("HTTP \(http.statusCode)")
        }
        if let refusal = refusal(in: data) { throw refusal }
        return (try parseSignKey(data), http.value(forHTTPHeaderField: "x-server-time"))
    }

    /// `{data: {signKey, epoch, expiresAt}}`, or the same body unwrapped. The
    /// fields arrive as numbers or numeric strings; the console reads both.
    static func parseSignKey(_ data: Data) throws -> XiaomiMiMoSignKey {
        struct Body: Decodable {
            let signKey: String?
            let epoch: Double?
            let expiresAt: Double?

            enum CodingKeys: String, CodingKey { case signKey, epoch, expiresAt }

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: CodingKeys.self)
                signKey = try? container.decode(String.self, forKey: .signKey)
                epoch = Self.number(container, .epoch)
                expiresAt = Self.number(container, .expiresAt)
            }

            private static func number(
                _ container: KeyedDecodingContainer<CodingKeys>, _ key: CodingKeys
            ) -> Double? {
                if let value = try? container.decode(Double.self, forKey: key) { return value }
                if let text = try? container.decode(String.self, forKey: key) { return Double(text) }
                return nil
            }
        }
        struct Envelope: Decodable { let data: Body? }
        let decoder = JSONDecoder()
        var body: Body?
        if let envelope = try? decoder.decode(Envelope.self, from: data), let payload = envelope.data {
            body = payload
        } else {
            body = try? decoder.decode(Body.self, from: data)
        }
        guard let body, let key = body.signKey, !key.isEmpty,
              let epoch = body.epoch, epoch.isFinite, epoch > 0
        else {
            throw XiaomiMiMoError.unreadableReply("sign key reply did not decode")
        }
        let lifetime = body.expiresAt.flatMap { $0.isFinite ? $0 : nil } ?? (epoch + 86_400)
        return XiaomiMiMoSignKey(
            key: key, epoch: Int(epoch), expiresAt: Date(timeIntervalSince1970: lifetime))
    }

    /// Signs the console's requests the way its own frontend does: a key from
    /// `/user/sign-key`, then `X-Sign` over the request lines, plus
    /// `X-Timestamp` and `X-Key-Epoch`. Its clock follows `x-server-time`, and
    /// one client shares the key across the three routes of a fetch.
    ///
    /// Locked rather than an actor because the three route calls are `async let`
    /// siblings: they share one key load, not three.
    final class XiaomiMiMoSigner: @unchecked Sendable {
        let cookie: String
        let transport: URLSession

        private typealias KeyLoad = Task<(key: XiaomiMiMoSignKey, serverTime: String?), Error>

        private let lock = NSLock()
        private var key: XiaomiMiMoSignKey?
        /// Numbered so a route that waited on an older load cannot put its key
        /// back over a newer one.
        private var loading: (id: Int, task: KeyLoad)?
        private var loads = 0
        private var offset: TimeInterval = 0

        init(cookie: String, session: URLSession) {
            self.cookie = cookie
            self.transport = session
        }

        /// The signature headers, and the key they were made with: a refusal
        /// is a refusal of that key (`invalidate`).
        func headers(
            for url: URL, method: String = "GET", body: String = ""
        ) async throws -> (headers: [String: String], key: XiaomiMiMoSignKey) {
            let key = try await currentKey()
            let clockOffset: TimeInterval = lock.withLock { () -> TimeInterval in self.offset }
            let timestamp = String(Int((ProviderInputs.current.now().timeIntervalSince1970 + clockOffset).rounded(.down)))
            let canonical = XiaomiMiMoClient.signingString(
                method: method, url: url, body: body, timestamp: timestamp)
            return ([
                "X-Sign": XiaomiMiMoClient.signature(canonical, key: key.key),
                "X-Timestamp": timestamp,
                "X-Key-Epoch": String(key.epoch),
            ], key)
        }

        /// `x-server-time` is milliseconds since 1970 (seconds for a server
        /// that answers the smaller number); the offset keeps timestamps inside
        /// the window the API accepts.
        func note(serverTime raw: String?) {
            guard let raw, let value = Double(raw), value.isFinite, value > 0 else { return }
            let serverSeconds = (value > 1_000_000_000_000 ? value : value * 1000) / 1000
            let offset = serverSeconds - ProviderInputs.current.now().timeIntervalSince1970
            lock.withLock { () -> Void in self.offset = offset }
        }

        /// Drops `refused`, unless another route has already replaced it.
        func invalidate(_ refused: XiaomiMiMoSignKey) {
            lock.withLock { () -> Void in
                if key == refused { key = nil }
            }
        }

        private func currentKey() async throws -> XiaomiMiMoSignKey {
            enum Decision {
                case ready(XiaomiMiMoSignKey)
                case wait(id: Int, task: KeyLoad)
            }
            // The lock is scoped: an `await` inside it would deadlock a second
            // route waiting on the same key load.
            let decision = lock.withLock { () -> Decision in
                // By the server's clock, which is the one that expires it.
                if let key, key.expiresAt.timeIntervalSince(ProviderInputs.current.now()) - offset > 60 { return .ready(key) }
                if let loading { return .wait(id: loading.id, task: loading.task) }
                let cookie = cookie
                let transport = transport
                let task = Task { try await XiaomiMiMoClient.loadSignKey(cookie: cookie, session: transport) }
                loads += 1
                loading = (loads, task)
                return .wait(id: loads, task: task)
            }
            switch decision {
            case .ready(let key):
                return key
            case .wait(let id, let task):
                do {
                    let loaded = try await task.value
                    note(serverTime: loaded.serverTime)
                    lock.withLock { () -> Void in
                        guard loading?.id == id else { return }
                        loading = nil
                        key = loaded.key
                    }
                    return loaded.key
                } catch {
                    lock.withLock { () -> Void in
                        if loading?.id == id { loading = nil }
                    }
                    throw error
                }
            }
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
